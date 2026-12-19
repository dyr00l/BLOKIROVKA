pluginManagement {
    repositories {
        google {
            content {
                includeGroupByRegex("com\\.android.*")
                includeGroupByRegex("com\\.google.*")
                includeGroupByRegex("androidx.*")
            }
        }
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "BLOKIROVKA"

include(":app")
include(":core:model")
include(":core:data")
include(":core:ui")
include(":engine:vpn")
include(":feature:home")
include(":feature:bypass")
include(":feature:vpn")
include(":feature:settings")
