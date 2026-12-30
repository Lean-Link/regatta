# Security

## Report a problem

Please do not open a public issue. Use GitHub's private form:
[Report a vulnerability](https://github.com/Lean-Link/regatta/security/advisories/new). Only you and the
maintainers see it. Say what you did, what happened, and which version you have (Help > About).

Regatta is a side project of [Lean-Link](https://lean-link.com), so there is no promised time for an answer.
Please give us a chance to publish a correction before you write about the problem.

Do not attach a real plan. An `.mpp` file also keeps the name and folders of whoever saved it.

## Which versions get corrections

The newest one. There are no corrections for older versions.

## What to look at

- **Files from others.** Regatta opens `.mpp`, XML, JSON and `.regatta` files, which someone else may have
  made. A file that makes it crash, hang, run other code, or read or write another file than the ones the plan
  names is a problem we want to hear about. A plan can name other files (subprojects, a resource pool), and
  Regatta reads those.
- **The MCP server, `regatta-mcp`.** It lets an assistant open, change and save plans. You should know:
  - It can open, save and export plan files in every folder that you can. It has no list of allowed folders.
  - It does not ask you before it saves or exports. It refuses to replace a file that is there already, unless
    the assistant says that it should (`overwrite`); an `.mpp` file that is another plan is never replaced. It
    marks these tools as destructive, so that the assistant's program can ask you first. Whether it does is up to
    that program.
  - A plan that shares resources has a second file, its pool. Saving the plan updates the pool, and going back to
    the plan's own resources does so at once, without a save.
  - The text in a plan (names, notes) reaches the assistant. In a plan from someone else it may be written to
    mislead it.
  - It talks only to the program that started it, over standard input and output, and opens no network port.
- **The network.** The program has no feature that uses it. If you see it connect to anything, tell us.

## What we know already

- The setup file is not signed, so Windows warns that the publisher is unknown. Take it only from this
  repository's releases.
- Plans are not encrypted, and Regatta does not open files that have a password.
