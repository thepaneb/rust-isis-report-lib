class IsisReport < Formula
  desc "Tabular reports with hierarchical layouts: HTML, PDF, XLSX, CSV and text"
  homepage "https://github.com/thepaneb/rust-isis-report-lib"
  url "https://github.com/thepaneb/rust-isis-report-lib/releases/download/v1.3.0/isis-report-1.3.0-aarch64-apple-darwin.tar.gz"
  sha256 "REPLACE_WITH_SHA256"
  license "MIT"
  version "1.3.0"

  def install
    bin.install "isis-report"
  end

  test do
    assert_match "isis-report", shell_output("#{bin}/isis-report --version")
  end
end
