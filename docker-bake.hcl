group "default" {
  targets = ["aurral-guard", "caddy", "check", "dashboard", "discord-posts", "admin-bot", "music-bot", "policy", "ratio", "sagas", "twitch-drops-bot", "ups"]
}

target "_image" {
  labels = {
    "org.opencontainers.image.source" = "https://github.com/Amaroke/Jellynas"
  }
}

target "aurral-guard" {
  inherits = ["_image"]
  target   = "aurral-guard"
  tags     = ["ghcr.io/amaroke/jellynas-aurral-guard:main"]
}

target "caddy" {
  inherits = ["_image"]
  context  = "services/caddy"
  tags     = ["ghcr.io/amaroke/jellynas-caddy:main"]
}

target "check" {
  inherits = ["_image"]
  target   = "check"
  tags     = ["ghcr.io/amaroke/jellynas-check:main"]
}

target "dashboard" {
  inherits = ["_image"]
  target   = "dashboard"
  tags     = ["ghcr.io/amaroke/jellynas-dashboard:main"]
}

target "discord-posts" {
  inherits = ["_image"]
  target   = "discord-posts"
  tags     = ["ghcr.io/amaroke/jellynas-discord-posts:main"]
}

target "admin-bot" {
  inherits = ["_image"]
  target   = "admin-bot"
  tags     = ["ghcr.io/amaroke/jellynas-admin-bot:main"]
}

target "music-bot" {
  inherits = ["_image"]
  target   = "music-bot"
  tags     = ["ghcr.io/amaroke/jellynas-music-bot:main"]
}

target "policy" {
  inherits = ["_image"]
  target   = "policy"
  tags     = ["ghcr.io/amaroke/jellynas-policy:main"]
}

target "ratio" {
  inherits = ["_image"]
  target   = "ratio"
  tags     = ["ghcr.io/amaroke/jellynas-ratio:main"]
}

target "sagas" {
  inherits = ["_image"]
  target   = "sagas"
  tags     = ["ghcr.io/amaroke/jellynas-sagas:main"]
}

target "twitch-drops-bot" {
  inherits = ["_image"]
  target   = "twitch-drops-bot"
  tags     = ["ghcr.io/amaroke/jellynas-twitch-drops-bot:main"]
}

target "ups" {
  inherits = ["_image"]
  target   = "ups"
  tags     = ["ghcr.io/amaroke/jellynas-ups:main"]
}
