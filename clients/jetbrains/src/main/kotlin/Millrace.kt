package dev.millrace

import com.intellij.lang.Commenter
import com.intellij.lang.Language
import com.intellij.openapi.fileTypes.LanguageFileType

internal object Millrace : Language("Millrace")

internal object MillraceFileType : LanguageFileType(Millrace) {
    override fun getName() = "Millrace"
    override fun getDescription() = "Millrace source"
    override fun getDefaultExtension() = "mr"
    override fun getIcon() = null
}

internal class LineComments : Commenter {
    override fun getLineCommentPrefix() = "//"
    override fun getBlockCommentPrefix() = null
    override fun getBlockCommentSuffix() = null
    override fun getCommentedBlockCommentPrefix() = null
    override fun getCommentedBlockCommentSuffix() = null
}
