class IsisReport < Formula
  desc "Tabular reports with hierarchical layouts: HTML, PDF, XLSX, CSV and text"
  homepage "https://github.com/thepaneb/rust-isis-report-lib"
  url "https://github.com/thepaneb/rust-isis-report-lib/releases/download/v2.0.0/isis-report-2.0.0-aarch64-apple-darwin.tar.gz"
  sha256 "da001bcec1e4db3f8fc997ad914a9cf85fbcbcd75ef7f8a6e63fe8c43d0aa156"
  license "MIT"
  version "2.0.0"

  def install
    bin.install "isis-report"
  end

  test do
    assert_match "isis-report", shell_output("#{bin}/isis-report --version")
  end
end
