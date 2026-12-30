package dev.millrace

import com.intellij.ide.trustedProjects.TrustedProjects
import com.intellij.openapi.actionSystem.ActionUpdateThread
import com.intellij.openapi.actionSystem.AnActionEvent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.service
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.project.DumbAwareAction
import com.intellij.platform.lsp.api.LspClientManager
import com.intellij.testFramework.LightVirtualFile
import java.time.LocalTime
import java.time.temporal.ChronoUnit

@Service(Service.Level.PROJECT)
internal class ServerLog {
    private val lines = ArrayDeque<String>()

    @Synchronized
    fun append(message: String) {
        if (lines.size == 128) lines.removeFirst()

        val time = LocalTime.now().truncatedTo(ChronoUnit.SECONDS)
        lines.addLast("$time  " + message.trim().take(2048))
    }

    @Synchronized
    fun snapshot() = lines.joinToString("\n").ifEmpty { "Millrace has not started yet." }
}

internal class ShowLog : DumbAwareAction() {
    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        val file = LightVirtualFile("Millrace.log", project.service<ServerLog>().snapshot())
        file.isWritable = false
        OpenFileDescriptor(project, file).navigate(true)
    }
}

internal class RestartServer : DumbAwareAction() {
    override fun getActionUpdateThread() = ActionUpdateThread.BGT

    override fun update(event: AnActionEvent) {
        event.presentation.isEnabled = event.project?.let { TrustedProjects.isProjectTrusted(it) } == true
    }

    override fun actionPerformed(event: AnActionEvent) {
        val project = event.project ?: return
        LspClientManager.getInstance(project).stopAndRestartClientsIfNeeded(MillraceProvider::class.java)
    }
}
