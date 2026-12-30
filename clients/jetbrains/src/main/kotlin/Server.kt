package dev.millrace

import com.intellij.execution.ExecutionException
import com.intellij.execution.configurations.GeneralCommandLine
import com.intellij.execution.process.ProcessListener
import com.intellij.execution.process.ProcessEvent
import com.intellij.execution.process.ProcessOutputTypes
import com.intellij.ide.plugins.PluginManagerCore
import com.intellij.ide.trustedProjects.TrustedProjects
import com.intellij.openapi.components.service
import com.intellij.openapi.extensions.PluginId
import com.intellij.openapi.project.Project
import com.intellij.openapi.util.Key
import com.intellij.openapi.util.SystemInfo
import com.intellij.openapi.vfs.JarFileSystem
import com.intellij.openapi.vfs.LocalFileSystem
import com.intellij.openapi.vfs.VirtualFile
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.platform.lsp.api.LspIntegrationProvider
import com.intellij.platform.lsp.api.LspServerListener
import com.intellij.platform.lsp.api.ProjectWideLspClientDescriptor
import com.intellij.platform.lsp.api.customization.LspCustomization
import com.intellij.platform.lsp.api.customization.LspFormattingSupport
import com.intellij.platform.lsp.api.customization.LspSemanticTokensSupport
import com.intellij.psi.PsiFile
import org.eclipse.lsp4j.InitializeResult
import org.eclipse.lsp4j.WorkspaceFolder
import java.nio.file.Files
import java.util.Locale
import kotlin.io.path.invariantSeparatorsPathString

class MillraceProvider : LspIntegrationProvider {
    override fun fileOpened(project: Project, file: VirtualFile, clientStarter: LspIntegrationProvider.LspClientStarter) {
        if (file.fileType == MillraceFileType && TrustedProjects.isProjectTrusted(project)) {
            clientStarter.ensureClientStarted(MillraceServer(project))
        }
    }
}

internal class MillraceServer(project: Project) : ProjectWideLspClientDescriptor(project, "Millrace") {
    private val plugin = checkNotNull(PluginManagerCore.getPlugin(PluginId.getId("dev.millrace.language")))
    private val library = plugin.pluginPath.resolve("lib/millrace.jar").invariantSeparatorsPathString + "!/"
    private val log = project.service<ServerLog>()

    override fun isSupportedFile(file: VirtualFile) = file.fileType == MillraceFileType

    override fun getLanguageId(file: VirtualFile) = "millrace"

    override fun createCommandLine(): GeneralCommandLine {
        if (!TrustedProjects.isProjectTrusted(project)) {
            throw ExecutionException("Trust this project before starting Millrace.")
        }

        val name = if (SystemInfo.isWindows) "millrace-lsp.exe" else "millrace-lsp"
        val binary = plugin.pluginPath.resolve("bin").resolve(name)

        if (!Files.isRegularFile(binary) || (!SystemInfo.isWindows && !Files.isExecutable(binary))) {
            throw ExecutionException("Reinstall the Millrace plugin for this platform. Cannot run $binary")
        }

        return GeneralCommandLine(binary.toString()).withWorkDirectory(binary.parent.toFile())
    }

    override fun startServerProcess() = try {
        log.append("Starting Millrace " + plugin.version)

        super.startServerProcess().also {
            it.addProcessListener(object : ProcessListener {
                override fun onTextAvailable(event: ProcessEvent, outputType: Key<*>) {
                    if (outputType == ProcessOutputTypes.STDERR) log.append(event.text)
                }

                override fun processTerminated(event: ProcessEvent) {
                    log.append("Stopped with exit code " + event.exitCode)
                }
            })
        }
    } catch (error: ExecutionException) {
        log.append(error.toString())
        throw error
    }

    override fun createInitializeParams() = super.createInitializeParams().apply {
        locale = Locale.getDefault().toLanguageTag()

        // A directory opened without an IDE module can have no content roots.
        if (workspaceFolders.isNullOrEmpty()) {
            val base = project.basePath?.let { LocalFileSystem.getInstance().findFileByPath(it) }
            if (base != null) {
                workspaceFolders = listOf(WorkspaceFolder(getFileUri(base), project.name))
            }
        }
    }

    override val lspServerListener = object : LspServerListener {
        override fun serverInitialized(params: InitializeResult) {
            val info = params.serverInfo

            if (info?.name != "millrace-lsp" || info.version != plugin.version) {
                log.append("Server version mismatch. Reinstall the plugin.")
                LspClientManager.getInstance(project).stopClients(MillraceProvider::class.java)
                throw ExecutionException("Millrace server version mismatch. Reinstall the plugin.")
            }

            log.append("Ready " + info.version)
        }
    }

    // Resolve only the source snapshot packaged with this exact server.
    // Jar entries are read-only and the reverse mapping preserves symbol identity.
    override fun findFileByUri(fileUri: String): VirtualFile? {
        if (!fileUri.startsWith("millrace:")) {
            return super.findFileByUri(fileUri)
        }

        if (!module.matches(fileUri)) {
            return null
        }

        return JarFileSystem.getInstance().findFileByPath(library + fileUri.removePrefix("millrace:/"))
    }

    override fun getFileUri(file: VirtualFile): String {
        if (file.fileSystem is JarFileSystem && file.path.startsWith(library)) {
            return "millrace:/" + file.path.removePrefix(library)
        }

        return super.getFileUri(file)
    }

    override val lspCustomization = object : LspCustomization() {
        override val diagnosticsCustomizer = Diagnostics(this@MillraceServer)

        override val semanticTokensCustomizer = object : LspSemanticTokensSupport() {
            override fun shouldAskServerForSemanticTokens(psiFile: PsiFile) = psiFile.fileType == MillraceFileType
        }

        override val formattingCustomizer = object : LspFormattingSupport() {
            override fun shouldFormatThisFileExclusivelyByServer(
                file: VirtualFile,
                ideCanFormatThisFileItself: Boolean,
                serverExplicitlyWantsToFormatThisFile: Boolean,
            ) = file.fileType == MillraceFileType && file.isWritable
        }
    }

    private companion object {
        val module = Regex("millrace:/std(/[A-Za-z0-9_]+)+[.]mr")
    }
}
