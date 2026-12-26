==========================
mimi: A Modern Build System
==========================

File: mimi.info,  Node: Top,  Next: Introduction,  Up: (dir)

mimi is a build system alternative to GNU Make, written in Rust. It
retains the rule-and-prerequisite model of Make while replacing
timestamp-based rebuild detection with content hashing, and adds
support for multiple configuration syntaxes, an optional remote cache,
and a diagnostics subsystem.

Copyright (C) 2026-2027 <NopAngel>

Permission is hereby granted, free of charge, to any person obtaining
a copy of this software and associated documentation files (the
"Software"), to deal in the Software without restriction, including
without limitation the rights to use, copy, modify, merge, publish,
distribute, sublicense, and/or sell copies of the Software, and to
permit persons to whom the Software is furnished to do so, subject to
the following conditions:

The above copyright notice and this permission notice shall be
included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND,
EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.
IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY
CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT,
TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE
SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

* Menu:

* Introduction::
* Installation::
* Invocation::
* Mimifile Syntaxes::
* Rules and Targets::
* Variables::
* Rebuild Detection::
* Cache::
* Dynamic Dependencies::
* Variants::
* Diagnostics::
* Watch Mode::
* Language Server::
* Reporting Bugs::
* License::

-------------
Introduction
-------------

mimi is a build automation tool.  It reads a description file, resolves
the dependency graph, and executes the recipes required to bring each
requested target up to date.

mimi differs from GNU Make in the following respects:

  * Rebuild decisions are made from content hashes (BLAKE3) rather
    than from file modification timestamps.  Changing a compiler flag
    in a recipe therefore invalidates the corresponding object files,
    even when the source tree is untouched.

  * Four description-file syntaxes are supported: an OCaml-like
    syntax (the default), GNU Make syntax, TOML, and Rhai.

  * File names containing spaces are handled natively when quoted.

  * A local or HTTP-accessible cache can be used to share build
    artifacts between machines.

  * A diagnostics subcommand (``mimi doctor``) reports, for every
    target, the reason a rebuild is required.

  * A ``watch`` mode and a minimal Language Server Protocol
    implementation are provided.

mimi is implemented in Rust.  It is a command-line utility with no
runtime dependencies beyond a POSIX shell (``/bin/sh``) for recipe
execution.

--------------
Installation
--------------

mimi is distributed as source and built with the Rust toolchain.

  $ git clone https://github.com/NopAngel/mimi
  $ cd mimi
  $ cargo build --release

The resulting binary is written to ``target/release/mimi``.  To
install it into ``$CARGO_HOME/bin``:

  $ cargo install --path .

mimi requires a Rust toolchain of at least version 1.75 and a POSIX
shell for recipe execution.  No other tools are required for the core
functionality.  A C compiler is needed only to build the example
projects shipped with the source tree.

-------------
Invocation
-------------

The general form of a mimi invocation is:

  mimi [OPTION]... [TARGET]...

If no TARGET is given, the first target found in the description file
is built.  If TARGET is given, only the named targets and their
transitive prerequisites are considered.

The following options are recognised:

``-f FILE, --file=FILE``
     Read the description from FILE.  The default is ``.mimifile``.

``-l LANG, --lang=LANG``
     Force the description syntax.  LANG may be one of ``ocaml``,
     ``make``, ``toml`` or ``rhai``.  If this option is omitted, the
     syntax is inferred from the file name.

``-j N, --jobs=N``
     Run up to N recipes in parallel.  The special value ``auto``
     selects the number of logical CPUs available.  The default is 1.

``-n, --dry-run``
     Print each recipe before execution and do not execute it.

``-k, --keep-going``
     Continue after a recipe fails, so that unrelated targets may
     still be built.

``-w, --watch``
     After the initial build, monitor the description file and its
     prerequisites and rebuild when changes are detected.

``-V K=V, --variant=K=V``
     Set a variant variable.  May be repeated.  See *Variants*.

``--cache=DIR``
     Enable a local, file-backed cache in DIR.

``--cache-url=URL``
     Enable an HTTP cache endpoint.  Artifacts are fetched with GET
     and stored with PUT.

In addition to the options above, mimi provides the following
subcommands:

``init``
     Generate a template description file.

``doctor``
     Report why each target would or would not be rebuilt.

``targets``
     List the targets declared in a description file.

``explain``
     Print the resolved dependency graph, in plain text or Graphviz
     DOT format.

``cost``
     Report per-target cost estimates and a Pareto front over the
     ``-j`` parameter.

``lsp``
     Start the Language Server Protocol implementation on standard
     input and output.

------------------
Mimifile Syntaxes
------------------

mimi accepts four description-file syntaxes.  When ``-l`` is not
given, the syntax is chosen from the file name:

=====================  ===============
File name              Syntax
=====================  ===============
.mimifile, *.mimi      OCaml
Makefile, *.mk         Make
*.toml                 TOML
*.rhai                 Rhai
=====================  ===============

OCaml-like syntax
~~~~~~~~~~~~~~~~~

The default syntax uses a small expression language derived from the
syntax of OCaml.  A description file is a sequence of top-level
declarations.

  let cc = "gcc"
  let cflags = "-Wall -O2"

  let compile src out =
    cc ^ " " ^ cflags ^ " -c " ^ src ^ " -o " ^ out

  rule "%.o" ["%.c"] = compile "$<" "$@"

  rule "app" ["main.o"; "util.o"] =
    cc ^ " " ^ cflags ^ " -o $@ $^"

  phony "clean" = "rm -f app *.o"

The ``let`` form introduces a value binding or a function.  Values
may be strings, lists, or functions.  String concatenation is written
``^``.  The forms ``rule`` and ``phony`` declare a rule or a phony
target respectively.  An expression may call the built-in function
``shell`` to obtain the output of a shell command.

Line continuations are supported: a line indented relative to the
preceding line is joined to it.  Comments begin with ``(*`` and end
with ``*)``.

Make syntax
~~~~~~~~~~~

When the Make syntax is selected, mimi accepts a subset of GNU Make
that includes variable assignment (``=``, ``:=``, ``?=``, ``+=``),
conditional directives (``ifeq``, ``ifneq``, ``ifdef``, ``ifndef``,
``else``, ``endif``), ``include`` and ``-include``, ``.PHONY``,
order-only prerequisites, pattern rules, and target-specific variables.
The ``define``/``endef`` and ``$(eval)`` constructs are also
recognised with the limitations described under *Variables*.

Recipes must be indented with a tab or with spaces.  A recipe line is
distinguished from an indented variable assignment by the presence of
an active rule: an indented line that is not preceded by an unindented
rule is interpreted as a variable assignment.

TOML syntax
~~~~~~~~~~~

In the TOML syntax, the description file is a TOML document with a
``[vars]`` table, an array of ``[[rule]]`` entries, and an array of
``[[phony]]`` entries.

  [vars]
  cc = "gcc"
  cflags = "-Wall -O2"

  [[rule]]
  targets = ["main.o"]
  prereqs = ["main.c"]
  recipes = ["$(cc) $(cflags) -c $< -o $@"]

  [[rule]]
  targets = ["app"]
  prereqs = ["main.o"]
  recipes = ["$(cc) $(cflags) -o $@ $^"]

  [[phony]]
  targets = ["clean"]
  recipes = ["rm -f app *.o"]

Variable references in recipes use the Make form ``$(NAME)``.  The
automatic variables described under *Variables* are available.

Rhai syntax
~~~~~~~~~~~

In the Rhai syntax, the description file is a Rhai script.  Three
functions are provided by the host: ``rule``, ``phony``, and ``var``.
Two additional functions, ``shell`` and ``glob``, are provided for
convenience.

  let cc = "gcc";
  let cflags = "-Wall -O2";

  rule(["%.o"], ["%.c"], [cc + " " + cflags + " -c $< -o $@"]);
  rule(["app"], ["main.o"], [cc + " " + cflags + " -o $@ $^"]);
  phony("clean", ["rm -f app *.o"]);

Top-level ``let`` bindings whose values are strings are copied into
the variable table used during recipe expansion.

-----------------
Rules and Targets
-----------------

A rule associates one or more targets with a list of prerequisites and
a list of recipes.  A recipe is a shell command executed by
``/bin/sh -c``.

Explicit rules
~~~~~~~~~~~~~~

An explicit rule names its targets literally.  Its recipes are
executed whenever mimi determines that the target is out of date and
the target is reachable from the requested target set.

Pattern rules
~~~~~~~~~~~~~

A pattern rule declares a target containing the character ``%``.  The
percent sign matches any non-empty substring of a target name.  The
matched substring, called the stem, is substituted for ``%`` in the
prerequisites and in the recipes.

The rule

  %.o: %.c
      $(CC) $(CFLAGS) -c $< -o $@

matches any file whose name ends in ``.o`` and requires the
corresponding ``.c`` file.  For a target ``main.o``, the stem is
``main``, the prerequisite is ``main.c``, and the automatic variables
``$<`` and ``$@`` expand to ``main.c`` and ``main.o``.

Order-only prerequisites
~~~~~~~~~~~~~~~~~~~~~~~~

A prerequisite appearing after a vertical bar in a rule is
*order-only*.  An order-only prerequisite must exist or be built
before the recipes of the rule are executed, but it does not
participate in the hash used to decide whether the target is out of
date.  This is typically used for output directories.

  build/%.o: src/%.c | build
      $(CC) $(CFLAGS) -c $< -o $@

  build:
      mkdir -p build

Phony targets
~~~~~~~~~~~~~

A target declared phony is always considered out of date.  It is used
for actions that do not correspond to files, such as ``clean``.  In
Make syntax, a phony target is declared with ``.PHONY``; in the OCaml
and Rhai syntaxes, with the ``phony`` form.

Target-specific variables
~~~~~~~~~~~~~~~~~~~~~~~~~

A variable assignment whose left-hand side is a target name applies
only to that target.  This is used to alter compilation flags for a
single target.

  main.o: CFLAGS += -g

The assignment above adds ``-g`` to ``CFLAGS`` when the recipes of
``main.o`` are expanded.  Target-specific variables do not affect
other targets and are not inherited by prerequisites.

-----------
Variables
-----------

mimi provides a variable table.  Variables may be introduced by
assignment, by variant specification, or by a language-specific
mechanism.

Assignment operators
~~~~~~~~~~~~~~~~~~~~

In Make syntax, the following assignment operators are recognised:

``=``
     Recursive assignment.  The value is expanded each time the
     variable is referenced.

``:=``
     Simple assignment.  The value is expanded once, at the point of
     the assignment.

``?=``
     Conditional assignment.  The assignment is performed only if the
     variable is not already defined.

``+=``
     Append.  The new value is separated from the previous value by a
     single space.

Variable expansion
~~~~~~~~~~~~~~~~~~

A variable reference of the form ``$(NAME)`` or ``${NAME}`` is
replaced by the value of NAME.  Recursive variables are expanded
again on each reference, so cycles in the definition graph are
possible; mimi limits expansion depth to 32.

A reference of the form ``$(NAME:OLD=NEW)`` performs a substitution.
The suffix OLD is replaced by NEW in every word of the value.  If OLD
contains a percent sign, the percent sign is treated as a pattern
match and NEW may reference the matched stem.

Automatic variables
~~~~~~~~~~~~~~~~~~~

The following variables are available inside recipes:

``$@``
     The name of the target.

``$<``
     The name of the first prerequisite.

``$^``
     The names of all prerequisites, separated by single spaces, with
     duplicates removed.

``$*``
     The stem of the pattern rule that matched.

Built-in functions
~~~~~~~~~~~~~~~~~~

The following functions are recognised inside ``$(...)`` references:

``$(shell COMMAND)``
     Execute COMMAND with ``/bin/sh`` and return its standard output
     with trailing newlines removed and internal newlines replaced by
     single spaces.

``$(wildcard PATTERN...)``
     Return the list of files matching the given shell patterns.

``$(subst FROM,TO,TEXT)``
     Replace FROM by TO in TEXT.

``$(patsubst PATTERN,REPLACEMENT,TEXT)``
     For every word in TEXT matching PATTERN, substitute the stem of
     the match for the percent sign in REPLACEMENT.

``$(filter PATTERN...,TEXT)``, ``$(filter-out PATTERN...,TEXT)``
     Select the words of TEXT that do or do not match any of the
     patterns.

``$(dir NAMES)``, ``$(notdir NAMES)``, ``$(basename NAMES)``
     Extract the directory part, the non-directory part, or the name
     without extension of each word.

``$(addprefix PREFIX,NAMES)``, ``$(addsuffix SUFFIX,NAMES)``
     Add a prefix or suffix to every word.

``$(firstword NAMES)``, ``$(lastword NAMES)``, ``$(words NAMES)``
     Return the first word, the last word, or the number of words.

``$(strip TEXT)``
     Remove leading, trailing, and repeated whitespace.

``$(call NAME,ARG1,ARG2,...)``
     Expand the value of NAME, substituting ``$(1)``, ``$(2)``, and so
     on with the corresponding arguments.

The ``$(eval TEXT)`` construct is recognised when it occupies an
entire line.  It expands TEXT and parses the result as Make syntax.
It is not recognised when it appears within a larger construct.

VPATH
~~~~~

The special variable ``VPATH`` may contain a colon-separated list of
directories.  When a prerequisite is not found in the current
directory and no rule produces it, mimi searches the directories
listed in VPATH in order.  The search also applies to the target
itself when no explicit rule exists.

As in GNU Make, ``$(wildcard ...)`` does not consult VPATH.  Patterns
must therefore name the directories explicitly.

------------------
Rebuild Detection
------------------

mimi determines whether a target must be rebuilt by comparing a hash
of its inputs with the hash recorded during the previous build.  Two
components are hashed:

  1. A *recipe hash*, which depends on the target name and on the
     text of the recipes, in order.

  2. A *prerequisite hash*, computed for every prerequisite as the
     BLAKE3 hash of its file content, or the sentinel string
     ``<missing>`` if the file does not exist.

The overall hash is the BLAKE3 hash of the recipe hash followed by the
prerequisite hashes, sorted by prerequisite name.  Sorting is
significant: an unsorted iteration would produce a different hash
for the same logical set of inputs, and the target would be rebuilt
on every invocation.  The current implementation sorts prerequisite
hashes by name before combining them.

A target is considered up to date if it exists, its overall hash
matches the value recorded in ``.mimi/state.json``, and it is not
phony.  Otherwise the target is rebuilt.

The state file is written at the end of every successful build.  It is
a JSON document containing, for each target, the overall hash, the
recipe hash, the per-prerequisite hashes, and an optional content hash
of the produced file.

Because the recipe text is hashed, changing a compiler flag in a
recipe invalidates every target whose recipe mentions that flag,
even if the corresponding source files are unchanged.  This is the
principal difference from timestamp-based build systems.

------------------
Cache
------------------

mimi can store the content of produced targets in a cache and later
restore it without executing the recipe.  A cache key is the overall
hash of the target as defined under *Rebuild Detection*.

The cache may be local, in a directory given by ``--cache=DIR``, or
remote, at an HTTP endpoint given by ``--cache-url=URL``.  In the
remote case, mimi issues a GET request to ``URL/XX/HASH``, where XX
is the first two characters of the hash, and a PUT request to the same
path when storing.

The cache has no authentication, no compression, and no expiration
policy.  It stores only the primary target of a rule.  These
limitations are documented so that users do not rely on the cache for
purposes for which it is not adequate.

Cache hits and misses are printed to standard output with a leading
``[cache hit]`` marker when a hit occurs.

---------------------
Dynamic Dependencies
---------------------

When a compilation recipe invokes the compiler with the options
``-MMD -MP`` (or ``-MD -MP``), the compiler emits a dependency file
listing the headers included by the source file.  mimi reads these
files after the recipe completes and records the discovered headers
in the state file.

On the next invocation, the recorded headers are appended to the
prerequisite list of the corresponding target.  A change to a header
therefore causes the object file to be rebuilt, even if the
corresponding ``.c`` file is unchanged.

The dependency file is expected at ``TARGET.d`` or at
``DIR/STEM.d``, where DIR and STEM are derived from the target name.
The parser understands line continuations and ignores the phantom
targets produced by ``-MP``.

Discovery occurs after the recipe has run.  Newly discovered
dependencies therefore take effect on the next invocation, not on the
current one.  This matches the behaviour of GNU Make.

----------
Variants
----------

A variant is a named value that is injected into the variable table
under both ``V_NAME`` and ``VARIANT_NAME``.  Variants are specified on
the command line:

  $ mimi -V mode=release -V arch=arm64

For every pair ``K=V``, the variables ``V_K`` and ``VARIANT_K`` are
set to ``V``.  Variant names are converted to upper case.  The
description file may consult these variables with the usual ``$(...)``
syntax or with ``ifeq``/``ifneq``.

Variants do not alter rule selection.  They alter variable expansion
only.  A description file that wishes to behave differently under
different variants must do so through conditional directives or
through substitutions that depend on the variant variables.

------------
Diagnostics
------------

The ``doctor`` subcommand reports, for every target reachable from the
requested set, whether it is up to date and, if not, why.  The
reasons are: the target does not exist, the target was never built,
the recipe hash changed, a prerequisite hash changed, or a
prerequisite was added or removed.

  $ mimi doctor -f mimi.mk app
  mimi doctor -- 5 target(s)

    src/main.c source file -- no recipes
    src/util.c source file -- no recipes
    main.o -> up-to-date
    util.o -> up-to-date
    app -> REBUILD
        recipe changed
          old: 9062f6c07bec...
          new: 5538a099da32...

The ``targets`` subcommand lists every target declared in a
description file, together with its kind (rule, pattern, phony, or
source) and the number of prerequisites and recipes.

  $ mimi targets -f mimi.mk

The ``explain`` subcommand prints the resolved graph.  With ``--dot``,
the output is a Graphviz DOT document suitable for
``dot -Tsvg``.

  $ mimi explain -f mimi.mk app --dot

The ``cost`` subcommand produces a cost estimate for each target.
When a description file does not declare explicit costs, mimi uses a
heuristic: one second per recipe, plus five milliseconds per character
of recipe text.  Cost declarations are accepted in the Make syntax
(``.cost TARGET TIME MONEY``) and in the OCaml syntax
(``cost "TARGET" TIME MONEY``).  The subcommand also prints a table of
approximate wall-clock times for a range of values of ``-j``.  The
estimate assumes that the critical path dominates and that
parallelism is otherwise perfect; it is an approximation.

The ``--budget-time`` and ``--budget-money`` options cause the
subcommand to exit with status 2 if the corresponding total exceeds
the given value.

-----------
Watch Mode
-----------

The ``-w`` option causes mimi to build the requested targets, then
monitor the description file and the prerequisites of the resolved
graph.  When a modification, creation, or removal is detected, the
build is repeated.

  $ mimi -w -f mimi.mk app

Changes are debounced: a burst of filesystem events is coalesced into
a single rebuild.  The debounce interval is 250 milliseconds.

The monitoring covers only files that exist when mimi starts and the
directories that contain missing prerequisites.  Files created in
directories that are not otherwise referenced are not monitored.

-----------------
Language Server
-----------------

The ``lsp`` subcommand starts a Language Server Protocol
implementation on standard input and output.  The server supports the
``documentSymbol`` request for OCaml-syntax description files: it
returns one symbol per target declared in the document.

  $ mimi lsp

The server does not currently provide hover, completion, definition,
or diagnostic information.  A file with a syntax error produces an
empty symbol list rather than a diagnostic.

The server may be registered with an editor by any of the usual
mechanisms.  For Helix, add to ``languages.toml``:

  [[language]]
  name = "mimi"
  scope = "source.mimi"
  file-types = ["mimi", "mimifile"]
  roots = [".mimi", ".git"]
  comment-token = "(*"
  language-servers = ["mimi-lsp"]

  [language-server.mimi-lsp]
  command = "/path/to/mimi"
  args = ["lsp"]

---------------
Reporting Bugs
---------------

Report bugs to the issue tracker at:

  https://github.com/NopAngel/mimi/issues

When reporting a bug, include the following information:

  * The version of mimi, as printed by ``mimi --version``.
  * The operating system and its version.
  * The Rust toolchain version, as printed by ``rustc --version``.
  * The description file that triggers the bug, reduced to the
    smallest example that reproduces the problem.
  * The command line used, and its complete output, including
    standard error.
  * The contents of ``.mimi/state.json``, if the bug concerns
    rebuild decisions.

If the bug is a crash, run mimi under a debugger or with the
environment variable ``RUST_BACKTRACE=1`` set, and include the
backtrace.

--------
License
--------

mimi is distributed under the MIT License.  See the file ``LICENSE`` in
the source distribution for the full text.