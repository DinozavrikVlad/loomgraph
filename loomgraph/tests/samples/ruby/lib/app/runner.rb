require "json"
require_relative "base"
require_relative "logging"
require "app/util/strings"

module App
  class Runner < Base
    include Logging

    attr_reader :helper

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

    # A method called bare: its reader, or what its body ends with.
    def assist_reader
      helper.help(6)
    end

    def build
      Helper.new
    end

    def assist_built
      build.help(7)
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
