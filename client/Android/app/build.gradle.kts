plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

android {
    ndkVersion = "29.0.14206865"
    namespace = "io.github.nulijiazaizhong.pictrelmesh"
    compileSdk {
        version = release(37)
    }

    defaultConfig {
        applicationId = "io.github.nulijiazaizhong.pictrelmesh"
        minSdk = 31
        targetSdk = 37
        versionCode = 7
        versionName = "0.7.0"

        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        debug {
            ndk.abiFilters += setOf("arm64-v8a", "x86_64")
        }
        release {
            ndk.abiFilters += "arm64-v8a"
            optimization {
                enable = true
                packageScope = setOf("androidx.**", "kotlin.**", "kotlinx.**")
            }
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }
    buildFeatures {
        compose = true
    }
}

abstract class RoomLinkManifest : DefaultTask() {
    @get:Input abstract val host: Property<String>
    @get:OutputFile abstract val manifest: RegularFileProperty

    @TaskAction
    fun generate() {
        manifest.get().asFile.writeText(
            """
            <manifest xmlns:android="http://schemas.android.com/apk/res/android">
                <application>
                    <activity android:name=".MainActivity">
                        <intent-filter android:autoVerify="true">
                            <action android:name="android.intent.action.VIEW" />
                            <category android:name="android.intent.category.DEFAULT" />
                            <category android:name="android.intent.category.BROWSABLE" />
                            <data android:scheme="https" android:host="${host.get()}" android:pathPrefix="/room/" />
                        </intent-filter>
                    </activity>
                </application>
            </manifest>
            """.trimIndent()
        )
    }
}

val roomHost = providers.gradleProperty("roomHost").orNull?.trim()?.lowercase()
if (!roomHost.isNullOrEmpty()) {
    val label = Regex("[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
    require(roomHost.length <= 253 && roomHost.split('.').all(label::matches)) {
        "roomHost 只能填写域名"
    }
    androidComponents.onVariants { variant ->
        val task = tasks.register<RoomLinkManifest>("generate${variant.name.replaceFirstChar { it.uppercase() }}RoomLinkManifest") {
            host.set(roomHost)
        }
        variant.sources.manifests.addGeneratedManifestFile(task, RoomLinkManifest::manifest)
    }
}

abstract class BuildViewer : DefaultTask() {
    @get:Inject abstract val exec: ExecOperations
    @get:Input abstract val variantName: Property<String>
    @get:Input abstract val ndk: Property<String>
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection
    @get:Internal abstract val script: RegularFileProperty
    @get:OutputDirectory abstract val libraries: DirectoryProperty

    @TaskAction
    fun build() {
        exec.exec {
            commandLine("pwsh", "-NoProfile", "-File", script.get().asFile,
                "-Ndk", ndk.get(), "-Variant", variantName.get(), "-OutputDir", libraries.get().asFile)
        }
    }
}

val ndkPath = androidComponents.sdkComponents.ndkDirectory.map { it.asFile.absolutePath }
val nativeDir = rootProject.layout.projectDirectory.dir("native")
val workspace = rootProject.layout.projectDirectory.dir("../..")
androidComponents.onVariants { variant ->
    val build = tasks.register<BuildViewer>("build${variant.name.replaceFirstChar { it.uppercase() }}Viewer") {
        variantName.set(variant.name)
        ndk.set(ndkPath)
        script.set(nativeDir.file("build-android.ps1"))
        sources.from(ndkPath.map { File(it, "source.properties") },
            workspace.file("Cargo.toml"), workspace.file("Cargo.lock"), workspace.dir("protocol"),
            nativeDir.asFileTree.matching { include("*.ps1", "Cargo.toml", "src/**/*.rs") })
    }
    variant.sources.jniLibs!!.addGeneratedSourceDirectory(build, BuildViewer::libraries)
}

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui)
    implementation(libs.androidx.compose.ui.graphics)
    implementation(libs.androidx.compose.ui.tooling.preview)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.lifecycle.viewmodel.ktx)
    implementation(libs.androidx.lifecycle.runtime.compose)
    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation(libs.androidx.compose.ui.test.junit4)
    androidTestImplementation(libs.androidx.espresso.core)
    androidTestImplementation(libs.androidx.junit)
    debugImplementation(libs.androidx.compose.ui.test.manifest)
    debugImplementation(libs.androidx.compose.ui.tooling)
}