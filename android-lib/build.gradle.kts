plugins {
    id("com.android.library") version "9.3.3"
    id("com.vanniktech.maven.publish") version "0.37.0"
}

group = "io.cloudwalkerlabs.speck"
version = providers.gradleProperty("speckVersion").orElse("0.1.0").get()

android {
    namespace = "io.cloudwalkerlabs.speck"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

dependencies {
    api("androidx.activity:activity:1.10.1")
    // `List` is a RecyclerView; apps get it through this library.
    api("androidx.recyclerview:recyclerview:1.4.0")
    // `NavigationDrawer` is a DrawerLayout; apps get it through this library.
    api("androidx.drawerlayout:drawerlayout:1.2.0")
    testImplementation("junit:junit:4.13.2")
}

// `./gradlew publishToMavenLocal` publishes io.cloudwalkerlabs.speck:android-lib:<version>.
// `./gradlew publishAndReleaseToMavenCentral` publishes to Maven Central.
mavenPublishing {
    publishToMavenCentral()
    if (project.hasProperty("signingInMemoryKey") ||
        project.hasProperty("signing.keyId") ||
        project.hasProperty("signing.gnupg.keyName")
    ) {
        signAllPublications()
    }

    coordinates(group.toString(), "android-lib", version.toString())

    pom {
        name.set("Speck UI Android Support Library")
        description.set("Java support classes (SpeckActivity, SpeckLayout, NativeCallback) for the Speck UI Rust framework's Android backend.")
        inceptionYear.set("2026")
        url.set("https://github.com/cloudwalkerlabs/reactive")
        licenses {
            license {
                name.set("MIT License")
                url.set("https://opensource.org/licenses/MIT")
                distribution.set("repo")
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
            url.set("https://github.com/cloudwalkerlabs/reactive")
            connection.set("scm:git:git://github.com/cloudwalkerlabs/reactive.git")
            developerConnection.set("scm:git:ssh://git@github.com/cloudwalkerlabs/reactive.git")
        }
    }
}
