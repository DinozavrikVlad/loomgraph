# Security policy

## Supported versions

Only the latest release gets fixes.

## What counts as a vulnerability

loomgraph reads the files of the folder it is given and writes the graph to
`loomgraph-out/` in that folder. To know which files to skip, it also reads
the ignore files of the folders above it and your global git ignore file.
Outside the folder, the program writes only:

- a new folder in the system's temporary folder for each call to a model,
  removed when the call ends, and left behind only if loomgraph is
  interrupted;
- a mark per agent session and per subagent in your cache folder
  (`loomgraph/told`), so the hook reminds each once; marks are kept seven
  days;
- `graph.html` next to the graph you name with `view --graph`;
- what `loomgraph install` sets up and `loomgraph uninstall` takes back: its
  plugins in your data folder and its entries in the agents' own settings.

Only `loomgraph link-docs` sends text to a model on its own, and only when
you run it. It calls Claude Code's command line, `claude`, or the program
`LOOMGRAPH_CLAUDE` names, signed in as you are, and gives it the paths of
the project's files and the full text of the Markdown sections that wait:
those with no answer, or whose answer names a node that is gone. No file of
code is sent. `loomgraph mcp` gives the same paths and sections, and the
graph's answers, to the agent that calls its tools.

These count as vulnerabilities:

- a file outside the given folder read or written other than as said
  above, including through a link or a path in a document; for
  `loomgraph mcp`, the given folder is the one it started in;
- text from the folder sent anywhere other than to that program or to the
  agent that calls `loomgraph mcp`, or sent by a command other than
  `link-docs` and `mcp`;
- an API key or another secret of yours written to the graph, a cache or a
  log.

## Reporting a vulnerability

Please report privately, not in a public issue:
[Report a vulnerability](https://github.com/profax/loomgraph/security/advisories/new).

Include the version (`loomgraph --version`), your system and the steps that
show the problem. You can expect a first answer within a week.
