package io.cloudwalkerlabs.kale.gradle

import org.gradle.testfixtures.ProjectBuilder
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class KalePluginTest {

    @Test
    fun `creates extension with default ABI`() {
        val project = ProjectBuilder.builder().build()
        project.pluginManager.apply("io.cloudwalkerlabs.kale.android")
        val ext = project.extensions.getByType(KaleExtension::class.java)
        assertEquals(listOf(DEFAULT_ABI), ext.abis.get())
    }

}
