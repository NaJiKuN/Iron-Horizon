plugins {
    id("com.android.library") version "9.1.1"
}

val pluginName = "IronHorizonAndroidPlugin"
val pluginPackageName = "com.ironhorizon.tacticalcommand.plugin"

android {
    namespace = pluginPackageName
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
        manifestPlaceholders["godotPluginName"] = pluginName
        manifestPlaceholders["godotPluginPackageName"] = pluginPackageName
    }

    lint {
        targetSdk = 36
        abortOnError = true
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro"
            )
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    testOptions {
        targetSdk = 36
    }
}

dependencies {
    // Official Godot 4.4.1-stable Android plugin runtime (compileOnly: provided by Godot export APK/AAB)
    compileOnly("org.godotengine:godot:4.4.1.stable")

    // Google Play Integrity API (Standard + Classic token requests)
    implementation("com.google.android.play:integrity:1.4.0")
    implementation("androidx.core:core-ktx:1.15.0")
}

// Copy built Release .aar + .gdap into godot_client/android/plugins/ when requested.
tasks.register<Copy>("copyReleasePluginToGodot") {
    dependsOn("assembleRelease")
    from(layout.buildDirectory.file("outputs/aar/${project.name}-release.aar"))
    from(layout.projectDirectory.file("${pluginName}.gdap"))
    into(layout.projectDirectory.dir("../godot_client/android/plugins"))
    rename("${project.name}-release.aar", "${pluginName}-release.aar")
}
