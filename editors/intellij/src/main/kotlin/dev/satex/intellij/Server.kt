package dev.satex.intellij

import com.intellij.openapi.project.Project
import com.redhat.devtools.lsp4ij.LanguageServerFactory
import com.redhat.devtools.lsp4ij.server.ProcessStreamConnectionProvider
import com.redhat.devtools.lsp4ij.server.StreamConnectionProvider

class SatexServerFactory : LanguageServerFactory {
    override fun createConnectionProvider(project: Project): StreamConnectionProvider = SatexConnection(project)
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
