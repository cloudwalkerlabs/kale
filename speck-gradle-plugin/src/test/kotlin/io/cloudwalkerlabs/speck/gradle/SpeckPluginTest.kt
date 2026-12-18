package io.cloudwalkerlabs.speck.gradle

import org.gradle.testfixtures.ProjectBuilder
import org.junit.jupiter.api.Assertions.assertEquals
import org.junit.jupiter.api.Test

class SpeckPluginTest {

    @Test
    fun `creates extension with default ABI`() {
        val project = ProjectBuilder.builder().build()
        project.pluginManager.apply("io.cloudwalkerlabs.speck.android")
        val ext = project.extensions.getByType(SpeckExtension::class.java)
        assertEquals(listOf(DEFAULT_ABI), ext.abis.get())
    }

}
