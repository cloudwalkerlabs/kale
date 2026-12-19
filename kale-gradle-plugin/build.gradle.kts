plugins {
    `kotlin-dsl`
    `maven-publish`
    id("com.gradle.plugin-publish") version "2.2.1"
    id("com.vanniktech.maven.publish") version "0.37.0"
}

group = "io.cloudwalkerlabs.kale"
apply(from = "../gradle/kale-version.gradle.kts")

repositories {
    google()
    mavenCentral()
}

dependencies {
    // Only the public variant API is needed; the consumer supplies AGP at runtime.
    compileOnly("com.android.tools.build:gradle-api:9.3.3")
    implementation("com.android.tools:sdk-common:32.3.3")

    testImplementation("com.android.tools.build:gradle-api:9.3.3")
    testImplementation(gradleTestKit())
    testImplementation("org.junit.jupiter:junit-jupiter:5.11.4")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

// AGP 9 runs on JDK 17+, so target 17 bytecode.
java {
    sourceCompatibility = JavaVersion.VERSION_17
    targetCompatibility = JavaVersion.VERSION_17
}

kotlin {
    compilerOptions.jvmTarget.set(org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17)
}

gradlePlugin {
    website.set("https://github.com/cloudwalkerlabs/kale")
    vcsUrl.set("https://github.com/cloudwalkerlabs/kale.git")

    plugins {
        create("kaleAndroidApplication") {
            id = "io.cloudwalkerlabs.kale.android.application"
            displayName = "Kale Android application"
            description = "Configures the standard Kale Android application host."
            tags.set(listOf("rust", "android", "cargo-ndk", "reactive"))
            implementationClass = "io.cloudwalkerlabs.kale.gradle.KaleApplicationPlugin"
        }
        create("kaleAndroid") {
            id = "io.cloudwalkerlabs.kale.android"
            displayName = "Kale Android"
            description = "Builds a Rust crate with cargo-ndk and packages it with the io.cloudwalkerlabs.kale Android support library."
            tags.set(listOf("rust", "android", "cargo-ndk", "reactive"))
            implementationClass = "io.cloudwalkerlabs.kale.gradle.KalePlugin"
        }
    }
}

mavenPublishing {
    publishToMavenCentral()
    if (project.hasProperty("signingInMemoryKey") ||
        project.hasProperty("signing.keyId") ||
        project.hasProperty("signing.gnupg.keyName")
    ) {
        signAllPublications()
    }

    pom {
        name.set("Kale Android Gradle Plugin")
        description.set("Builds Rust code and packages the Kale Android runtime and standalone host.")
        url.set("https://github.com/cloudwalkerlabs/kale")
        licenses {
            license {
                name.set("MIT License")
                url.set("https://opensource.org/licenses/MIT")
            }
        }
        developers {
            developer {
                id.set("cloudwalkerlabs")
                name.set("Cloudwalker Labs")
                url.set("https://github.com/cloudwalkerlabs")
            }
        }
        scm {
            url.set("https://github.com/cloudwalkerlabs/kale")
            connection.set("scm:git:https://github.com/cloudwalkerlabs/kale.git")
            developerConnection.set("scm:git:ssh://git@github.com/cloudwalkerlabs/kale.git")
        }
    }
}

// Expose the plugin version at runtime so it can add the matching android-lib dependency.
val generateVersionSource = tasks.register("generateVersionSource") {
    val outDir = layout.buildDirectory.dir("generated/kaleVersion")
    val pluginVersion = project.version.toString()
    inputs.property("version", pluginVersion)
    outputs.dir(outDir)
    doLast {
        val file = outDir.get().file("io/cloudwalkerlabs/kale/gradle/PluginVersion.kt").asFile
        file.parentFile.mkdirs()
        file.writeText(
            """
            |package io.cloudwalkerlabs.kale.gradle
            |
            |internal const val PLUGIN_VERSION = "$pluginVersion"
            |""".trimMargin()
        )
    }
}

kotlin.sourceSets.named("main") {
    kotlin.srcDir(generateVersionSource)
}

tasks.test {
    useJUnitPlatform()
}
