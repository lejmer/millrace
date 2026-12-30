package dev.millrace

import com.intellij.codeInsight.editorActions.SimpleTokenSetQuoteHandler
import com.intellij.extapi.psi.ASTWrapperPsiElement
import com.intellij.extapi.psi.PsiFileBase
import com.intellij.lang.ASTNode
import com.intellij.lang.BracePair
import com.intellij.lang.PairedBraceMatcher
import com.intellij.lang.ParserDefinition
import com.intellij.lang.PsiParser
import com.intellij.lexer.Lexer
import com.intellij.lexer.LexerBase
import com.intellij.openapi.editor.colors.TextAttributesKey
import com.intellij.openapi.fileTypes.SingleLazyInstanceSyntaxHighlighterFactory
import com.intellij.openapi.fileTypes.SyntaxHighlighterBase
import com.intellij.openapi.project.Project
import com.intellij.psi.FileViewProvider
import com.intellij.psi.PsiFile
import com.intellij.psi.TokenType
import com.intellij.psi.tree.IElementType
import com.intellij.psi.tree.IFileElementType
import com.intellij.psi.tree.TokenSet

// Only editor delimiters need synchronous token boundaries while typing.
// All colours, including comments and strings, come from the server.
private val delimiters = "()[]{}".associateWith { IElementType(it.toString(), Millrace) }
private val string = IElementType("STRING", Millrace)
private val comment = IElementType("COMMENT", Millrace)
private val text = IElementType("TEXT", Millrace)

// Keep a flat editor file so IntelliJ uses Millrace's commenter, brackets and
// token provider. All grammar, recovery and symbol lookup stay in Rust.
internal class EditorFile : ParserDefinition {
    private val root = IFileElementType(Millrace)

    override fun getFileNodeType() = root
    override fun getCommentTokens() = TokenSet.create(comment)
    override fun getStringLiteralElements() = TokenSet.create(string)
    override fun createElement(node: ASTNode) = ASTWrapperPsiElement(node)
    override fun createLexer(project: Project?): Lexer = Delimiters()

    override fun createFile(viewProvider: FileViewProvider) = object : PsiFileBase(viewProvider, Millrace) {
        override fun getFileType() = MillraceFileType
    }

    override fun createParser(project: Project?) = PsiParser { type, builder ->
        val file = builder.mark()
        while (!builder.eof()) builder.advanceLexer()
        file.done(type)
        builder.treeBuilt
    }
}

internal class Brackets : PairedBraceMatcher {
    override fun getPairs() = arrayOf(
        BracePair(delimiters.getValue('('), delimiters.getValue(')'), false),
        BracePair(delimiters.getValue('['), delimiters.getValue(']'), false),
        BracePair(delimiters.getValue('{'), delimiters.getValue('}'), true),
    )

    override fun isPairedBracesAllowedBeforeType(lbraceType: IElementType, contextType: IElementType?) = true
    override fun getCodeConstructStart(file: PsiFile, openingBraceOffset: Int) = openingBraceOffset
}

internal class Quotes : SimpleTokenSetQuoteHandler(TokenSet.create(string))

internal class EditorHighlighter : SingleLazyInstanceSyntaxHighlighterFactory() {
    override fun createHighlighter() = object : SyntaxHighlighterBase() {
        override fun getHighlightingLexer() = Delimiters()
        override fun getTokenHighlights(tokenType: IElementType) = TextAttributesKey.EMPTY_ARRAY
    }
}

private class Delimiters : LexerBase() {
    private var source: CharSequence = ""
    private var end = 0
    private var from = 0
    private var to = 0
    private var kind: IElementType? = null

    override fun start(buffer: CharSequence, startOffset: Int, endOffset: Int, initialState: Int) {
        source = buffer
        end = endOffset
        to = startOffset
        advance()
    }

    override fun getState() = 0
    override fun getBufferSequence() = source
    override fun getBufferEnd() = end
    override fun getTokenStart() = from
    override fun getTokenEnd() = to
    override fun getTokenType() = kind

    override fun advance() {
        from = to

        if (from >= end) {
            kind = null
            return
        }

        val first = source[to++]
        kind = when {
            first == '/' && to < end && source[to] == '/' -> {
                while (to < end && source[to] != '\n') to++
                comment
            }

            first == '"' -> {
                while (to < end && source[to] != '\n') {
                    when (source[to++]) {
                        '"' -> break
                        '\\' -> if (to < end && source[to] != '\n') to++
                    }
                }
                string
            }

            first in delimiters -> delimiters[first]
            first.isWhitespace() -> {
                while (to < end && source[to].isWhitespace()) to++
                TokenType.WHITE_SPACE
            }
            first.isLetterOrDigit() || first == '_' -> {
                while (to < end && (source[to].isLetterOrDigit() || source[to] == '_')) to++
                text
            }

            first.isHighSurrogate() && to < end && source[to].isLowSurrogate() -> {
                to++
                text
            }

            else -> text
        }
    }
}
