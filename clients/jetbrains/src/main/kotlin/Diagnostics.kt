package dev.millrace

import com.intellij.codeInsight.intention.IntentionAction
import com.intellij.openapi.editor.Editor
import com.intellij.openapi.fileEditor.OpenFileDescriptor
import com.intellij.openapi.project.Project
import com.intellij.platform.lsp.api.LspClientDescriptor
import com.intellij.platform.lsp.api.customization.LspDiagnosticsSupport
import com.intellij.psi.PsiFile
import org.eclipse.lsp4j.Diagnostic
import org.eclipse.lsp4j.Location

// IntelliJ's default label only shows the message. Keep the compiler code
// visible and make each related source location reachable from Alt+Enter.
internal class Diagnostics(private val descriptor: LspClientDescriptor) : LspDiagnosticsSupport() {
    override fun getMessage(diagnostic: Diagnostic): String {
        val message = super.getMessage(diagnostic)
        val code = diagnostic.code?.left ?: return message

        return "[$code] $message"
    }

    override fun getTooltip(diagnostic: Diagnostic) = getMessage(diagnostic)

    override fun customizeQuickFixes(
        diagnostic: Diagnostic,
        quickFixes: List<IntentionAction>,
    ): List<IntentionAction> {
        val related = diagnostic.relatedInformation ?: return quickFixes

        return quickFixes + related.map { RelatedLocation(descriptor, it.location) }
    }
}

private class RelatedLocation(
    private val descriptor: LspClientDescriptor,
    private val location: Location,
) : IntentionAction {
    private val start = location.range.start

    override fun getFamilyName() = "Go to related Millrace location"

    override fun getText(): String {
        val file = location.uri.substringAfterLast('/')
        return "$familyName ($file:${start.line + 1}:${start.character + 1})"
    }

    override fun startInWriteAction() = false
    override fun isAvailable(project: Project, editor: Editor?, file: PsiFile?) = !project.isDisposed

    override fun invoke(project: Project, editor: Editor?, file: PsiFile?) {
        val target = descriptor.findFileByUri(location.uri) ?: return
        OpenFileDescriptor(project, target, start.line, start.character).navigate(true)
    }
}
