# Goes in github.com/Henriqueprodr/homebrew-tap/Casks/iris-assistant.rb
# After each release: set version, and sha256 from the release's SHA256SUMS.txt.
cask "iris-assistant" do
  version "0.1.1"
  sha256 "72956ffde104669bd7d6ac9c43d5aa6fb62e242f4baa0cfa3bab878a6a6289b5"

  url "https://github.com/Henriqueprodr/iris-assistant/releases/download/v#{version}/Iris-#{version}.zip"
  name "Iris"
  desc "Screen-aware voice companion that points, draws and operates the computer"
  homepage "https://github.com/Henriqueprodr/iris-assistant"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on arch: :arm64
  depends_on macos: :ventura

  app "Iris.app"

  # Ad-hoc signed, not notarized: strip quarantine so it opens without the Gatekeeper prompt.
  postflight_steps do
    run "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "{{appdir}}/Iris.app"]
  end

  uninstall launchctl: "Iris",
            quit:      "io.github.henriqueprodr.iris-assistant",
            delete:    "~/Library/LaunchAgents/Iris.plist"

  zap trash: [
    "~/Library/Application Support/Iris",
    "~/Library/Caches/io.github.henriqueprodr.iris-assistant",
    "~/Library/WebKit/io.github.henriqueprodr.iris-assistant",
  ]
end
