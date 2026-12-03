require "json"
require_relative "base"
require_relative "logging"
require "app/util/strings"

module App
  class Runner < Base
    include Logging

    def initialize
      @helper = Helper.new
    end

    def run
      start(Util::Strings::MAX)
      self.stop
      log(Util::Strings.upper("go"))
      Helper.new.help(1)
    end

    def assist
      local = Helper.new
      local.help(2)
    end

    def assist_field
      @helper.help(3)
    end

    def report
      logger = Logger.new($stdout)
      logger.log(Logger::INFO, "done")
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
