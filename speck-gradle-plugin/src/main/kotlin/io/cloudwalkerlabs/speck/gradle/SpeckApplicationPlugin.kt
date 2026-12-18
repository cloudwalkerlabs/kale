package io.cloudwalkerlabs.speck.gradle

import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.JavaVersion
import org.gradle.api.Plugin
import org.gradle.api.Project

class SpeckApplicationPlugin : Plugin<Project> {
    override fun apply(project: Project) {
        project.pluginManager.apply("com.android.application")
        project.pluginManager.apply("io.cloudwalkerlabs.speck.android")

        val android = project.extensions.getByType(ApplicationExtension::class.java)
        android.compileSdk = 36
        android.defaultConfig.minSdk = 26
        android.defaultConfig.targetSdk = 36
        android.compileOptions.sourceCompatibility = JavaVersion.VERSION_17
        android.compileOptions.targetCompatibility = JavaVersion.VERSION_17

        val speck = project.extensions.getByType(SpeckExtension::class.java)
        speck.libraryName.convention(speck.packageName.map { it.replace('-', '_') })
        val components = project.extensions.getByType(ApplicationAndroidComponentsExtension::class.java)
        components.onVariants { variant ->
            variant.manifestPlaceholders.put("speckLibName", speck.libraryName)
        }
        project.dependencies.add("implementation", "io.cloudwalkerlabs.speck:standalone-host:$PLUGIN_VERSION")
    }
}
