package dev.satex.intellij

import com.intellij.openapi.application.ApplicationManager
import com.intellij.openapi.components.PersistentStateComponent
import com.intellij.openapi.components.Service
import com.intellij.openapi.components.State
import com.intellij.openapi.components.Storage
import com.intellij.openapi.options.Configurable
import com.intellij.openapi.options.ConfigurationException
import com.intellij.openapi.project.ProjectManager
import com.intellij.openapi.ui.TextFieldWithBrowseButton
import com.intellij.ui.components.JBTextField
import com.intellij.util.ui.FormBuilder
import com.redhat.devtools.lsp4ij.LanguageServerManager
import com.redhat.devtools.lsp4ij.ServerStatus
import javax.swing.JComponent
import javax.swing.JPanel

@Service(Service.Level.APP)
@State(name = "SatexSettings", storages = [Storage("satex.xml")])
class SatexSettings : PersistentStateComponent<SatexSettings.Data> {
    /** Mirrors satex.path, satex.server.maxMemory and satex.server.maxCores of the VS Code extension. */
    data class Data(var path: String = "", var maxMemory: String = "2GiB", var cores: Int = 2)

    private var data = Data()
    override fun getState() = data
    override fun loadState(state: Data) { data = state }

    companion object {
        fun get(): SatexSettings = ApplicationManager.getApplication().getService(SatexSettings::class.java)
    }
}

class SatexConfigurable : Configurable {
    private val path = TextFieldWithBrowseButton().apply { toolTipText = "Empty: satex on the PATH" }
    private val memory = JBTextField()
    private val cores = JBTextField()
    private var panel: JPanel? = null

    override fun getDisplayName() = "SaTeX"

    override fun createComponent(): JComponent {
        val p = FormBuilder.createFormBuilder()
            .addLabeledComponent("Path to satex (empty: PATH):", path)
            .addLabeledComponent("Memory limit of the server (empty: satex default):", memory)
            .addLabeledComponent("Threads of the server (0: no limit):", cores)
            .addComponentFillVertically(JPanel(), 0).panel
        panel = p
        return p
    }

    override fun isModified(): Boolean {
        val s = SatexSettings.get().state
        return path.text.trim() != s.path || memory.text.trim() != s.maxMemory || cores.text.trim() != s.cores.toString()
    }

    override fun apply() {
        val s = SatexSettings.get().state
        val threads = cores.text.trim().toIntOrNull()?.takeIf { it >= 0 }
            ?: throw ConfigurationException("Threads: a whole number, 0 for no limit")
        s.path = path.text.trim()
        s.maxMemory = memory.text.trim()
        s.cores = threads
        // a running server keeps its command line: start it again with the new one
        ProjectManager.getInstance().openProjects.forEach { project ->
            val servers = LanguageServerManager.getInstance(project)
            if (servers.getServerStatus("satex") == ServerStatus.started) {
                servers.start("satex", LanguageServerManager.StartOptions().setForceRestart(true))
            }
        }
    }

    override fun reset() {
        val s = SatexSettings.get().state
        path.text = s.path
        memory.text = s.maxMemory
        cores.text = s.cores.toString()
    }
}
