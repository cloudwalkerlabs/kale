package io.cloudwalkerlabs.speck.gradle

import com.android.build.api.variant.AndroidComponentsExtension
import org.gradle.api.Plugin
import org.gradle.api.Project

/**
 * `io.cloudwalkerlabs.speck.android`: builds a Rust crate with cargo-ndk for each Android
 * variant, packages the resulting `.so` files, and adds the
 * `io.cloudwalkerlabs.speck:android-lib` support library.
 *
 * Apply together with `com.android.application` or `com.android.library`.
 */
class SpeckPlugin : Plugin<Project> {

    override fun apply(project: Project) {
        val ext = project.extensions.create("speck", SpeckExtension::class.java)
        ext.abis.convention(
            project.providers.gradleProperty("speck.abis")
                .orElse(DEFAULT_ABI)
                .map(::parseAbis)
        )
        ext.resDir.convention("res")

        var configured = false
        val configure = {
            if (!configured) {
                configured = true
                configureAndroid(project, ext)
            }
        }
        project.pluginManager.withPlugin("com.android.application") { configure() }
        project.pluginManager.withPlugin("com.android.library") { configure() }

        project.afterEvaluate {
            if (!configured) {
                throw org.gradle.api.GradleException(
                    "Plugin io.cloudwalkerlabs.speck.android requires com.android.application or com.android.library " +
                        "to be applied to ${project.path}."
                )
            }
        }
    }

    private fun configureAndroid(project: Project, ext: SpeckExtension) {
        val androidComponents = project.extensions.getByType(AndroidComponentsExtension::class.java)

        // AGP's NDK, used as ANDROID_NDK_HOME if the environment lacks one. Resolution may fail
        // (for example no NDK installed); cargo-ndk then falls back to its own lookup.
        val ndkDir = project.provider {
            runCatching { androidComponents.sdkComponents.ndkDirectory.orNull?.asFile?.absolutePath }.getOrNull()
        }

        androidComponents.onVariants(androidComponents.selector().all()) { variant ->
            val name = variant.name.replaceFirstChar { it.uppercase() }
            val task = project.tasks.register("cargoNdkBuild$name", CargoNdkBuild::class.java) {
                crateDir.set(ext.crateDir)
                packageName.set(ext.packageName)
                abis.set(ext.abis)
                platform.set(variant.minSdk.apiLevel)
                debuggable.set(variant.debuggable)
                cargoProfile.set(ext.cargoProfile)
                this.ndkDir.set(ndkDir)
                outputDir.set(project.layout.buildDirectory.dir("speck/jniLibs/${variant.name}"))
            }
            variant.sources.jniLibs?.addGeneratedSourceDirectory(task, CargoNdkBuild::outputDir)

            val vectorTask = project.tasks.register(
                "convertSpeckVectors$name",
                ConvertSpeckVectors::class.java
            ) {
                val resolvedRes = ext.crateDir.zip(ext.resDir) { crate, rel -> crate.dir(rel) }
                resDir.set(
                    project.provider {
                        val candidate = resolvedRes.orNull
                        if (candidate != null && candidate.asFile.isDirectory) candidate else null
                    }
                )
                outputDir.set(project.layout.buildDirectory.dir("speck/vectorRes/${variant.name}"))
            }
            variant.sources.res?.addGeneratedSourceDirectory(vectorTask, ConvertSpeckVectors::outputDir)
        }

        project.dependencies.add("implementation", "io.cloudwalkerlabs.speck:android-lib:$PLUGIN_VERSION")
    }
}
