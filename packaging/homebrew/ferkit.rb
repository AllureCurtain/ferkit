class Ferkit < Formula
  desc "Offline Privacy Airlock, verification gates, and MCP/CLI tools for AI agents"
  homepage "https://github.com/AllureCurtain/ferkit"
  version "0.1.0"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    url "https://github.com/AllureCurtain/ferkit/releases/download/v#{version}/ferkit-#{version}-macos-universal.tar.gz"
    sha256 "REPLACE_WITH_SHA256_FROM_RELEASE_SHA256SUMS_TXT"
  end

  on_linux do
    on_intel do
      url "https://github.com/AllureCurtain/ferkit/releases/download/v#{version}/ferkit-#{version}-linux-x64.tar.gz"
      sha256 "REPLACE_WITH_SHA256_FROM_RELEASE_SHA256SUMS_TXT"
    end
  end

  def install
    bin.install "ferkit"
    doc.install "LICENSE-MIT" if File.exist?("LICENSE-MIT")
    doc.install "LICENSE-APACHE" if File.exist?("LICENSE-APACHE")
    doc.install "THIRD_PARTY_NOTICES.md" if File.exist?("THIRD_PARTY_NOTICES.md")
  end

  test do
    assert_match "json-format", shell_output("#{bin}/ferkit tools list")
  end
end
