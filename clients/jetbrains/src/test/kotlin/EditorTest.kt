package dev.millrace.test

import com.intellij.lang.LanguageBraceMatching
import com.intellij.lang.LanguageCommenters
import com.intellij.openapi.actionSystem.ActionManager
import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.application.EDT
import com.intellij.openapi.application.ModernApplicationStarter
import com.intellij.openapi.application.readAction
import com.intellij.openapi.command.WriteCommandAction
import com.intellij.openapi.fileEditor.FileDocumentManager
import com.intellij.openapi.fileEditor.FileEditorManager
import com.intellij.openapi.fileEditor.FileEditorOpenRequest
import com.intellij.openapi.project.Project
import com.intellij.openapi.project.ex.ProjectManagerEx
import com.intellij.openapi.util.Disposer
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.LspClient
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.platform.lsp.api.LspClientManagerListener
import com.intellij.platform.lsp.api.LspServerState
import com.intellij.platform.lsp.api.customization.LspDiagnosticsSupport
import com.intellij.platform.lsp.api.customization.LspSemanticTokensSupport
import com.intellij.psi.PsiManager
import dev.millrace.MillraceProvider
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.eclipse.lsp4j.CompletionParams
import org.eclipse.lsp4j.DefinitionParams
import org.eclipse.lsp4j.Diagnostic
import org.eclipse.lsp4j.DiagnosticRelatedInformation
import org.eclipse.lsp4j.DocumentFormattingParams
import org.eclipse.lsp4j.DocumentSymbolParams
import org.eclipse.lsp4j.FormattingOptions
import org.eclipse.lsp4j.HoverParams
import org.eclipse.lsp4j.Location
import org.eclipse.lsp4j.Position
import org.eclipse.lsp4j.Range
import org.eclipse.lsp4j.ReferenceContext
import org.eclipse.lsp4j.ReferenceParams
import org.eclipse.lsp4j.SemanticTokensParams
import java.nio.file.Files
import java.nio.file.Path

// Only the isolated profile receives this separate test plugin.
class EditorTest : ModernApplicationStarter() {
    override suspend fun start(args: List<String>) {
        val root = Path.of(args.last())

        try {
            withTimeout(90_000) {
                val manager = ProjectManagerEx.getInstanceEx()
                val project = checkNotNull(manager.openProjectAsync(root))

                try {
                    exercise(project, root)
                } finally {
                    withContext(Dispatchers.EDT) {
                        val editors = FileEditorManager.getInstance(project)
                        editors.openFiles.forEach { editors.closeFile(it) }
                    }
                    LspClientManager.getInstance(project).stopClients(MillraceProvider::class.java)
                    manager.forceCloseProjectAsync(project, false)
                }
            }

            Files.writeString(root.resolve("passed"), "Millrace editor checks passed")
        } catch (error: Throwable) {
            error.printStackTrace()
            Files.writeString(root.resolve("failed"), error.stackTraceToString())
        } finally {
            val app = ApplicationManager.getApplication()
            if (!app.isUnitTestMode) app.exit()
        }
    }

    private suspend fun exercise(project: Project, root: Path) {
        val file = checkNotNull(LocalFileSystem.getInstance().refreshAndFindFileByNioFile(root.resolve("experiments.mr")))
        check(file.fileType.name == "Millrace") { file.fileType.name }

        val manager = LspClientManager.getInstance(project)
        val diagnostics = Channel<VirtualFile>(Channel.UNLIMITED)
        val lifetime = Disposer.newDisposable()
        Disposer.register(project, lifetime)

        manager.addListener(object : LspClientManagerListener {
            override fun diagnosticsReceived(lspClient: LspClient, file: VirtualFile) {
                if (lspClient.providerClass == MillraceProvider::class.java) diagnostics.trySend(file)
            }
        }, lifetime, false)

        suspend fun awaitReport(target: VirtualFile) {
            withTimeout(15_000) {
                while (diagnostics.receive() != target) continue
            }
        }

        FileEditorManager.getInstance(project).openFile(file, FileEditorOpenRequest.defaults())
        val client = runningClient(manager)
        awaitReport(file)
        val providerUri = checkLanguageServices(project, file, client, root)
        val provider = checkNotNull(client.descriptor.findFileByUri(providerUri))

        checkDiskEdits(root, provider) { visible ->
            awaitReport(file)
            checkVisibility(client, file, provider, visible)
        }

        FileEditorManager.getInstance(project).openFile(provider, FileEditorOpenRequest.defaults())
        awaitReport(provider)
        checkBufferEdits(project, provider) { visible ->
            awaitReport(file)
            checkVisibility(client, file, provider, visible)
        }
    }

    private suspend fun checkVisibility(client: LspClient, file: VirtualFile, provider: VirtualFile, visible: Boolean) {
        val source = readAction { checkNotNull(FileDocumentManager.getInstance().getDocument(file)).text }
        val uri = definition(client, file, position(source, "Sundvik"))

        // On Windows a disk URI can have C: where an open document uses c%3A.
        if (visible) {
            check(client.descriptor.findFileByUri(checkNotNull(uri)) == provider)
        } else {
            check(uri == null)
        }
    }

    private fun position(source: String, name: String): Position {
        check(name in source)
        val prefix = source.substringBefore(name)
        return Position(prefix.count { it == '\n' }, prefix.substringAfterLast('\n').length)
    }

    private suspend fun definition(client: LspClient, file: VirtualFile, position: Position): String? {
        val params = DefinitionParams(client.getDocumentIdentifier(file), position)
        return client.sendRequest { it.textDocumentService.definition(params) }?.left?.singleOrNull()?.uri
    }

    private suspend fun checkLanguageServices(
        project: Project,
        file: VirtualFile,
        client: LspClient,
        root: Path,
    ): String {
        val document = client.getDocumentIdentifier(file)

        check(client.initializeResult?.serverInfo?.name == "millrace-lsp")
        val actions = ActionManager.getInstance()
        checkNotNull(actions.getAction("Millrace.Restart"))
        checkNotNull(actions.getAction("Millrace.Log"))

        readAction {
            val psi = checkNotNull(PsiManager.getInstance(project).findFile(file))
            check(psi.language.id == "Millrace")
            check(LanguageCommenters.INSTANCE.forLanguage(psi.language)?.lineCommentPrefix == "//")
            check(LanguageBraceMatching.INSTANCE.forLanguage(psi.language)?.pairs?.size == 3)
            val support = client.descriptor.lspCustomization.semanticTokensCustomizer as LspSemanticTokensSupport
            check(support.shouldAskServerForSemanticTokens(psi)) { "No highlights for ${psi.fileType}" }
            val keyword = checkNotNull(support.getTextAttributesKey("keyword", emptyList()))
            val type = checkNotNull(support.getTextAttributesKey("type", emptyList()))
            check(keyword != type)
        }

        val tokens = client.sendRequest { it.textDocumentService.semanticTokensFull(SemanticTokensParams(document)) }
        check(!tokens?.data.isNullOrEmpty()) { "No semantic tokens" }

        val source = Files.readString(root.resolve("experiments.mr"))

        val site = position(source, "Sundvik")
        val providerUri = checkNotNull(definition(client, file, site))
        check(providerUri.endsWith("/sundvik.mr"))
        val library = checkNotNull(definition(client, file, position(source, "finance")))
        check(library == "millrace:/std/finance.mr") { library }

        readAction {
            val target = checkNotNull(client.descriptor.findFileByUri(library))
            check(!target.isWritable && client.descriptor.getFileUri(target) == library)
            check(client.descriptor.findFileByUri("millrace:/std/../META-INF/plugin.xml") == null)
        }

        val diagnosticsSupport = client.descriptor.lspCustomization.diagnosticsCustomizer as LspDiagnosticsSupport
        val span = Range(site, site)
        val issue = Diagnostic(span, "Example").apply {
            setCode("MR-B002")
            relatedInformation = listOf(DiagnosticRelatedInformation(Location(providerUri, span), "Related"))
        }
        check(diagnosticsSupport.getMessage(issue).contains("MR-B002"))
        check(diagnosticsSupport.customizeQuickFixes(issue, emptyList()).single().text.contains("sundvik.mr"))

        val symbols = client.sendRequest { it.textDocumentService.documentSymbol(DocumentSymbolParams(document)) }
        check(symbols.orEmpty().any { it.right?.name == "Annual" })

        val references = ReferenceParams(document, site, ReferenceContext(true))
        val uses = client.sendRequest { it.textDocumentService.references(references) }.orEmpty()
        check(uses.any { it.uri == providerUri } && uses.any { it.uri == document.uri })

        val hover = client.sendRequest { it.textDocumentService.hover(HoverParams(document, site)) }
        check(hover?.contents?.right?.value?.contains("10,000 residents") == true) { "Missing hover: $hover" }

        val completions = client.sendRequest { it.textDocumentService.completion(CompletionParams(document, site)) }
        val scenario = completions?.left.orEmpty().single { it.label == "Sundvik" }
        check(scenario.documentation?.right?.value?.contains("10,000 residents") == true)

        val formatting = DocumentFormattingParams(document, FormattingOptions(4, true))
        checkNotNull(client.sendRequest { it.textDocumentService.formatting(formatting) })

        return providerUri
    }

    private suspend fun checkDiskEdits(root: Path, provider: VirtualFile, verify: suspend (Boolean) -> Unit) {
        val disk = root.resolve("sundvik.mr")
        val original = Files.readString(disk)

        try {
            Files.writeString(disk, original.replace("scenario Sundvik", "scenario ChangedOnDisk"))
            provider.refresh(false, false)
            verify(false)
        } finally {
            Files.writeString(disk, original)
            provider.refresh(false, false)
        }

        verify(true)
    }

    private suspend fun checkBufferEdits(project: Project, provider: VirtualFile, verify: suspend (Boolean) -> Unit) {
        val buffer = readAction { checkNotNull(FileDocumentManager.getInstance().getDocument(provider)) }
        val offset = readAction { buffer.text.indexOf("Sundvik") }

        suspend fun rename(name: String) {
            withContext(Dispatchers.EDT) {
                WriteCommandAction.runWriteCommandAction(project) {
                    buffer.replaceString(offset, offset + "Sundvik".length, name)
                }
            }
        }

        rename("Renamed")
        verify(false)

        rename("Sundvik")
        verify(true)
    }

    private suspend fun runningClient(manager: LspClientManager): LspClient {
        while (true) {
            val client = manager.getClients(MillraceProvider::class.java).firstOrNull()
            if (client?.state == LspServerState.Running) return client
            check(client?.state != LspServerState.ShutdownUnexpectedly) { "Millrace stopped during startup" }
            delay(100)
        }
    }
}
