plugins {
    id("com.android.application") version "9.3.3"
    id("io.cloudwalkerlabs.kale.android")
}

android {
    namespace = "io.cloudwalkerlabs.kale.mountback"
    compileSdk = 36
    enableKotlin = false

    defaultConfig {
        applicationId = "io.cloudwalkerlabs.kale.mountback"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "1.0"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

kale {
    crateDir.set(file("../rust"))
    packageName.set("kale-android-mount-back-fixture")
}
