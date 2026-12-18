cask "memo" do
  arch arm: "arm64", intel: "x64"

  version "1.0.0"
  sha256 arm:   "1b98da98def6e90496f455a6af2b36e3a23258d571453425513cef4fc4abd248",
         intel: "fb8d6ae9429a97be0be818964dce7a6c283efa4099a890f47f9805759403ef61"

  url "https://github.com/onursercanyilmaz/memo/releases/download/v#{version}/Memo-#{version}-#{arch}.dmg",
      verified: "github.com/onursercanyilmaz/memo/"
  name "Memo"
  desc "Ultra-lightweight, blazing-fast open-source clipboard manager built with pure Rust"
  homepage "https://onursercanyilmaz.github.io/memo/"

  livecheck do
    url :url
    strategy :github_latest
  end

  app "Memo.app"

  zap trash: [
    "~/Library/Application Support/Memo",
    "~/Library/Preferences/com.onursercanyilmaz.memo.plist",
  ]
end
