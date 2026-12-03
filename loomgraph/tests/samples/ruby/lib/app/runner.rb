require "json"
require_relative "base"
require_relative "logging"
require "app/util/strings"

module App
  class Runner < Base
    include Logging

    def run
      start(Util::Strings::MAX)
      self.stop
      log(Util::Strings.upper("go"))
      Helper.new.help(1)
    end

    def self.shared
      new
    end

    private

    def start(width); end

    def stop; end
  end

  class Helper
    def help(n); end
  end
end
