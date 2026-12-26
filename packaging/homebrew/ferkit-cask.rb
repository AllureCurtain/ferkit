cask "ferkit" do
  version "0.1.0"
  sha256 "REPLACE_WITH_SHA256_FROM_RELEASE_SHA256SUMS_TXT"

  url "https://github.com/AllureCurtain/ferkit/releases/download/v#{version}/FerKit-#{version}.dmg"
  name "FerKit"
  desc "Offline Privacy Airlock, verification gates, and 120 Hz GPUI visual inspector"
  homepage "https://github.com/AllureCurtain/ferkit"

  livecheck do
    url :url
    strategy :github_latest
  end

  app "FerKit.app"
  binary "#{appdir}/FerKit.app/Contents/MacOS/ferkit"

  zap trash: [
    "~/.config/ferkit",
    "~/Library/Application Support/ferkit",
  ]
end
