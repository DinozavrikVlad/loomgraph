# Security policy

## Supported versions

Only the latest release gets fixes.

## What counts as a vulnerability

loomgraph reads the files of the folder it is given and writes the graph to
`loomgraph-out/` in that folder. Outside it, the program writes only:

- a new folder in the system's temporary folder for each call to a model,
  removed when the call ends;
- a file per agent session in your cache folder (`loomgraph/told`), so the
  hook reminds a session once;
- what `loomgraph install` sets up and `loomgraph uninstall` takes back: its
  plugins in your data folder and its entries in the agents' own settings.

Only `loomgraph link-docs` sends text out, and only when you run it. It
calls Claude Code's command line, `claude`, signed in as you are, and gives
it the paths of the project's files and the full text of the Markdown
sections that have no answer yet. No file of code is sent.

These count as vulnerabilities:

- a file outside the given folder read or written other than as said
  above, including through a link or a path in a document;
- text from the folder sent anywhere other than to that `claude`, or sent
  by a command other than `link-docs`;
- an API key or another secret of yours written to the graph, a cache or a
  log.

## Reporting a vulnerability

Please report privately, not in a public issue:
[Report a vulnerability](https://github.com/profax/loomgraph/security/advisories/new).

Include the version (`loomgraph --version`), your system and the steps that
show the problem. You can expect a first answer within a week.
