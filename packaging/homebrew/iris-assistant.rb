# Goes in github.com/Henriqueprodr/homebrew-tap/Casks/iris-assistant.rb
# After each release: set version, and sha256 from the release's SHA256SUMS.txt.
cask "iris-assistant" do
  version "0.1.0"
  sha256 "44822b260e102717d1df4818de3bcb2c87ab039a79b3f1c5fbdbd7ed32dd49ea"

  url "https://github.com/Henriqueprodr/iris-assistant/releases/download/v#{version}/Iris-#{version}.zip"
  name "Iris"
  desc "Screen-aware voice companion that points, draws and can use your Mac"
  homepage "https://github.com/Henriqueprodr/iris-assistant"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :ventura"
  depends_on arch: :arm64

  app "Iris.app"

  # Ad-hoc signed, not notarized: strip quarantine so it opens without the Gatekeeper prompt.
  postflight do
    system_command "/usr/bin/xattr", args: ["-dr", "com.apple.quarantine", "#{appdir}/Iris.app"]
  end

  uninstall quit:      "io.github.henriqueprodr.iris-assistant",
            launchctl: "Iris",
            delete:    "~/Library/LaunchAgents/Iris.plist"

  zap trash: [
    "~/Library/Application Support/Iris",
    "~/Library/Caches/io.github.henriqueprodr.iris-assistant",
    "~/Library/WebKit/io.github.henriqueprodr.iris-assistant",
  ]
end
