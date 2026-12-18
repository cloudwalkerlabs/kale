import org.tomlj.Toml

buildscript {
    repositories {
        mavenCentral()
    }
    dependencies {
        classpath("org.tomlj:tomlj:2.2.0")
    }
}

val workspaceVersion = providers.fileContents(layout.projectDirectory.file("../Cargo.toml")).asText.map { manifest ->
    val cargo = Toml.parse(manifest)
    check(!cargo.hasErrors()) {
        "Invalid root Cargo.toml:\n" + cargo.errors().joinToString("\n")
    }
    cargo.getString("workspace.package.version")
        ?: error("Expected a version in [workspace.package] in the root Cargo.toml")
}

version = providers.gradleProperty("speckVersion").orElse(workspaceVersion).get()
