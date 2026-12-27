cask "bridge" do
  arch arm: "aarch64"

  version "0.2.0"
  # Replace placeholder sha256 with the actual hash of Bridge_0.2.0_aarch64.dmg from SHA256SUMS after tagging v0.2.0
  sha256 "0000000000000000000000000000000000000000000000000000000000000000"

  url "https://github.com/LitrumCoder/Bridge/releases/download/v#{version}/Bridge_#{version}_#{arch}.dmg",
      verified: "github.com/LitrumCoder/Bridge/"
  name "Bridge"
  desc "Shared cursor, keyboard, clipboard, BLAKE3 files, MIDI, and Fleet Control over LAN QUIC"
  homepage "https://litrumcoder.github.io/Bridge/"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :ventura"

  app "Bridge.app"

  zap trash: [
    "~/Library/Application Support/app.bridge.desktop",
    "~/Library/Application Support/Bridge",
    "~/Library/Caches/app.bridge.desktop",
    "~/Library/LaunchAgents/app.bridge.bridged.plist",
    "~/Library/Preferences/app.bridge.desktop.plist",
  ]
end
