# Security policy

## Supported versions

Only the latest release gets fixes.

## What counts as a vulnerability

loomgraph reads the files of the folder it is given and writes the graph
next to them. When a model is set up, it sends the text of changed
documents to that model's API. These count as vulnerabilities:

- a file outside the given folder read or written, including through a
  link or a path in a document;
- text from the folder sent anywhere other than the model API the user set
  up, or sent when no model is set up;
- an API key written to the graph, a cache or a log.

## Reporting a vulnerability

Please report privately, not in a public issue:
[Report a vulnerability](https://github.com/profax/loomgraph/security/advisories/new).

Include the version (`loomgraph --version`), your system and the steps that
show the problem. You can expect a first answer within a week.
