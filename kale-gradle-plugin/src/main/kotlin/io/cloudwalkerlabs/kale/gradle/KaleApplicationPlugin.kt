package io.cloudwalkerlabs.kale.gradle

import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.variant.ApplicationAndroidComponentsExtension
import org.gradle.api.JavaVersion
import org.gradle.api.Plugin
import org.gradle.api.Project

class KaleApplicationPlugin : Plugin<Project> {
    override fun apply(project: Project) {
        project.pluginManager.apply("com.android.application")
        project.pluginManager.apply("io.cloudwalkerlabs.kale.android")

        val android = project.extensions.getByType(ApplicationExtension::class.java)
        android.compileSdk = 36
        android.defaultConfig.minSdk = 26
        android.defaultConfig.targetSdk = 36
        android.compileOptions.sourceCompatibility = JavaVersion.VERSION_17
        android.compileOptions.targetCompatibility = JavaVersion.VERSION_17

        val kale = project.extensions.getByType(KaleExtension::class.java)
        kale.libraryName.convention(kale.packageName.map { it.replace('-', '_') })
        val components = project.extensions.getByType(ApplicationAndroidComponentsExtension::class.java)
        components.onVariants { variant ->
            variant.manifestPlaceholders.put("kaleLibName", kale.libraryName)
        }
        project.dependencies.add("implementation", "io.cloudwalkerlabs.kale:standalone-host:$PLUGIN_VERSION")
    }
}
