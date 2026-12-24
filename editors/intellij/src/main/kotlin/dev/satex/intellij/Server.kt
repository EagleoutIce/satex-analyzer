package dev.satex.intellij

import com.intellij.ide.impl.isTrusted
import com.intellij.openapi.project.Project
import com.intellij.openapi.vfs.VirtualFile
import com.redhat.devtools.lsp4ij.client.features.LSPClientFeatures
import com.redhat.devtools.lsp4ij.LanguageServerFactory
import com.redhat.devtools.lsp4ij.server.ProcessStreamConnectionProvider
import com.redhat.devtools.lsp4ij.server.StreamConnectionProvider

class SatexServerFactory : LanguageServerFactory {
    override fun createConnectionProvider(project: Project): StreamConnectionProvider = SatexConnection(project)

    // no server on a project the user has not trusted: it reads the project's files and settings
    override fun createClientFeatures(): LSPClientFeatures = object : LSPClientFeatures() {
        override fun isEnabled(file: VirtualFile): Boolean = project.isTrusted() && super.isEnabled(file)
    }
}

/** Runs `satex lsp` on stdio, like the VS Code extension does. */
class SatexConnection(project: Project) : ProcessStreamConnectionProvider() {
    init {
        commands = satexCommand(SatexSettings.get().state)
        setWorkingDirectory(project.basePath)
    }
}

/** The server command for `s`: memory and threads as the VS Code extension passes them. */
fun satexCommand(s: SatexSettings.Data): MutableList<String> {
    val args = mutableListOf(s.path.ifBlank { "satex" }, "lsp")
    if (s.maxMemory.isNotBlank()) args += listOf("--max-memory", s.maxMemory)
    if (s.cores > 0) args += listOf("--threads", s.cores.toString())
    return args
}
