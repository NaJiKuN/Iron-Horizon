import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.library") version "8.9.1"
    id("org.jetbrains.kotlin.android") version "2.1.20"
}

val pluginName = "IronHorizonAndroidPlugin"
val pluginPackageName = "com.ironhorizon.plugin"

android {
    namespace = pluginPackageName
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
    }

    lint {
        targetSdk = 36
        abortOnError = false
    }

    buildTypes {
        release {
            isMinifyEnabled = false
        }
        debug {
            isMinifyEnabled = false
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    kotlin {
        compilerOptions {
            jvmTarget.set(JvmTarget.JVM_17)
        }
    }
}

dependencies {
    // MANDATORY: Godot library MUST be declared strictly as `compileOnly` (never `implementation`)
    // so Godot runtime classes are never duplicated inside the exported plugin `.aar`.
    compileOnly("org.godotengine:godot:4.4.1.stable")

    // Google Play Integrity API & Google Play Asset Delivery runtime helpers
    implementation("com.google.android.play:integrity:1.4.0")
    implementation("com.google.android.play:asset-delivery:2.3.0")
}

val copyReleaseAarToGodot by tasks.registering(Copy::class) {
    dependsOn("assembleRelease")
    from(layout.buildDirectory.file("outputs/aar/android_plugin_kotlin-release.aar"))
    into(layout.projectDirectory.dir("../godot_client/android/plugins"))
    rename { "$pluginName.release.aar" }
}

val copyDebugAarToGodot by tasks.registering(Copy::class) {
    dependsOn("assembleDebug")
    from(layout.buildDirectory.file("outputs/aar/android_plugin_kotlin-debug.aar"))
    into(layout.projectDirectory.dir("../godot_client/android/plugins"))
    rename { "$pluginName.debug.aar" }
}
