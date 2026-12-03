<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Reports the credential-isolation problems of workflow jobs (#478).
 */
final class WorkflowJobInspector
{
    /**
     * Write-capable credentials. A job that references one of them is privileged.
     * CODECOV_TOKEN is deliberately absent: it can only upload coverage reports to Codecov
     * and cannot write to the repository, so jobs that run tests with it stay unprivileged.
     */
    private const PRIVILEGED_SECRETS = [
        'VILNACRM_APP_PRIVATE_KEY',
        'VILNACRM_APP_ID',
        'GPG_PRIVATE_KEY',
        'GPG_PASSPHRASE',
    ];
    private const TOKEN_ACTIONS = ['actions/create-github-app-token', 'tibdex/github-app-token'];
    private const UNTRUSTED_USES = ['super-linter', 'setup-node', 'shivammathur/setup-php'];
    private const UNTRUSTED_COMMANDS = ['make', 'composer', 'npm', 'npx', 'yarn', 'docker', 'php'];
    private const INTERPRETERS = [
        'bash', 'sh', 'zsh', 'python', 'python3', 'node', 'perl', 'ruby', 'source', '\.',
        'xargs', 'awk', 'env', 'eval', 'exec',
    ];
    private const BUILTIN_SHELLS = ['bash', 'sh', 'pwsh', 'powershell', 'python', 'cmd'];
    private const LITERAL_SECRET_ACCESS
        = '/\bsecrets\s*(?:\.\s*[A-Za-z_][\w-]*|\[\s*([\'"])[\w-]+\1\s*\])/i';
    private const COMMAND_START = '(?:^|[\s;&|(`])';
    /**
     * A quoted argument of `echo` or `printf` that the shell prints without running (group 1 is
     * the command and its earlier arguments): single quotes, or double quotes without `$(` or a
     * backtick, since command substitution runs. The other alternatives match an escaped
     * character or any other quoted string, which is kept as it is.
     */
    private const PRINTED_ARGUMENT = '/((?<![\w.\/-])(?:echo|printf)(?:[ \t]+(?:-\w+|""))*[ \t]+)
        (?:\'[^\'\n]*\'|"(?:[^"\\\\\n$`]|\\\\.|\$(?!\())*")
        |\\\\.|\'[^\']*\'|"(?:[^"\\\\]|\\\\.)*"/x';
    /**
     * The only directory whose files a privileged workflow_run job may execute. It holds a
     * separate checkout of the default branch (path: trusted), not the pull request's files, so
     * its scripts are as trusted as the workflow definition itself. A path with `..` is never
     * accepted, and a pull request that ships this path is rejected by the workflow.
     */
    private const TRUSTED_DIRECTORY = 'trusted';
    private const TRUSTED_PLACEHOLDER = 'TRUSTEDPATH';
    /**
     * PR-controlled paths: a bare or ./-prefixed scripts/, bin/ or vendor/ path, also below
     * $GITHUB_WORKSPACE. Paths inside TRUSTED_DIRECTORY are masked before this is applied.
     */
    private const UNTRUSTED_PATHS = '#(?<![\w./-])(?:\./)?' . self::PR_SCRIPT_DIRECTORIES
        . '|GITHUB_WORKSPACE\}?/' . self::PR_SCRIPT_DIRECTORIES . '#';
    private const PR_SCRIPT_DIRECTORIES = '(?:scripts|bin|vendor)/';
    private const TRUSTED_PATH = '#^(?:\./)?trusted(?:/|$)#';
    private const TRUSTED_ROOT_PATH = '#^(?:\./)?trusted/?$#';
    private const TRUSTED_RUN_INTERPRETERS = 'bash|sh|zsh|python3?|node|perl|ruby|source|\.';
    /**
     * A run block that starts with the guard
     * `if [ -e trusted ] || [ -L trusted ]; then [echo "..."]; exit 1; fi`, so it fails when the
     * pull request already ships the trusted path or a symlink there. Text that only prints or
     * quotes the guard is not at the start of the script and does not count, and nothing may
     * follow `fi` on its line, so `fi &` (a background job) or `fi || true` gives no evidence.
     * The optional message holds no backslash, `$` or backtick, so it cannot hide the guard, and
     * a `;` or a newline must separate it from `exit 1` (`echo "x" exit 1` only prints). Inside
     * a command only spaces and tabs count, so a newline cannot split `exit` from `1`.
     */
    private const RESERVATION = '#\A\s*
        if[ \t]+\[[ \t]+-e[ \t]+trusted[ \t]+\][ \t]+\|\|[ \t]+\[[ \t]+-L[ \t]+trusted[ \t]+\]
        [ \t]*;[ \t]*then(?:[ \t]+|[ \t]*\n\s*)
        (?:echo[ \t]+"[^"\n\\\\$`]*"(?:[ \t]*;\s*|[ \t]*\n\s*))?
        exit[ \t]+1(?:[ \t]*;\s*|[ \t]*\n\s*)fi[ \t]*;?[ \t]*(?:\n|\z)#x';
    private const NO_EVIDENCE = ['root' => false, 'reserved' => null, 'verified' => null];
    private const ROOT_WRITTEN = ['root' => true, 'reserved' => null, 'verified' => null];
    /**
     * Status functions let a step run after an earlier step failed, so a failed reservation
     * would not stop it.
     */
    private const STATUS_FUNCTIONS = '/\b(?:always|failure|cancelled)\s*\(/';
    /**
     * Contexts whose value cannot change between the steps of a job. `steps.<id>` is stable
     * only for a step that finished before the evidence; `env`, `job` and `runner` can change
     * (for example through $GITHUB_ENV).
     */
    private const STABLE_CONTEXTS = ['github', 'vars', 'inputs', 'steps'];
    /**
     * Pure expression functions. Any other function, such as hashFiles() (reads the work tree)
     * or a status function (`!success()` turns true after a failure), can change its value
     * between steps.
     */
    private const STABLE_FUNCTIONS = [
        'contains', 'startsWith', 'endsWith', 'format', 'join', 'toJSON', 'fromJSON',
    ];

    /**
     * Problems of a job or workflow fragment of a pull_request workflow: it must be read-only,
     * so it may not reference a write-capable credential.
     *
     * @param array<array-key, array|scalar|null> $node
     *
     * @return list<string>
     */
    public function readOnlyProblems(array $node): array
    {
        $problems = [];
        if ($this->referencesPrivilegedCredential($node)) {
            $problems[] = 'pull_request workflow references a privileged secret or token action';
        }
        if ($this->accessesSecretsAggregate($node)) {
            $problems[] = 'pull_request workflow accesses secrets other than as secrets.NAME';
        }
        foreach ($this->steps($node) as $step) {
            if ($this->checkoutKeepsCredentials($step)) {
                $problems[] = 'actions/checkout without persist-credentials: false';
            }
        }

        return array_values(array_unique($problems));
    }

    /**
     * Problems of a job of a workflow_run workflow: it is privileged, so it may not run
     * code that comes from the pull request.
     *
     * @param array<array-key, array|scalar|null> $job
     * @param string $workflowShell the shell of the workflow level `defaults.run.shell`, or ''
     *
     * @return list<string>
     */
    public function privilegedProblems(array $job, string $workflowShell = ''): array
    {
        $shell = $this->defaultShell($job);
        $shell = $shell === '' ? $workflowShell : $shell;
        $problems = [];
        $evidence = self::NO_EVIDENCE;
        $earlier = [];
        foreach ($this->stepsInDirectory($job) as $step) {
            $trusted = $this->trustedApplies($step, $evidence);
            $stepProblems = $this->stepProblems($step, $shell, $trusted);
            $problems = [...$problems, ...$stepProblems];
            $evidence = $this->trustedEvidence($step, $evidence, $earlier);
            $earlier[] = is_string($step['id'] ?? null) ? $step['id'] : '';
        }

        return array_values(array_unique($problems));
    }

    /**
     * The `defaults.run.shell` of a workflow or job, or '' when it has none.
     *
     * @param array<array-key, array|scalar|null> $node
     */
    public function defaultShell(array $node): string
    {
        $defaults = $node['defaults'] ?? null;
        $run = is_array($defaults) ? ($defaults['run'] ?? null) : null;
        $shell = is_array($run) ? ($run['shell'] ?? null) : null;
        if ($shell === null) {
            return '';
        }

        return is_string($shell) ? $shell : '(not a string)';
    }

    /**
     * Tracks whether trusted/ provably holds the default branch. It does only after a verified
     * checkout into trusted/; when another checkout ran before it, a reservation step must have
     * rejected a trusted path shipped by the pull request. Any later write to trusted/ by
     * another checkout or action removes the evidence. A reservation or checkout counts with
     * the `if:` condition it ran under (null: no evidence); one with continue-on-error does not.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     * @param list<string> $earlier the ids of the steps before this one
     *
     * @return array{root: bool, reserved: ?string, verified: ?string}
     */
    private function trustedEvidence(array $step, array $evidence, array $earlier): array
    {
        if ($this->isReservation($step)) {
            return [...$evidence, 'reserved' => $this->guard($step, $earlier)];
        }
        if (!$this->usesAny($step, ['actions/checkout'])) {
            return $this->invalidatesTrusted($step) ? self::ROOT_WRITTEN : $evidence;
        }
        if (!$this->writesTrustedRoot($step)) {
            return $this->checksOutDisjoint($step) ? $evidence : self::ROOT_WRITTEN;
        }
        $guard = $this->trustedCheckoutIsForeign($step) ? null : $this->guard($step, $earlier);
        $reserved = !$evidence['root'] || $evidence['reserved'] === $guard;

        return [...$evidence, 'verified' => $reserved ? $guard : null];
    }

    /**
     * True when the run block, comments aside, starts with the fixed reservation guard. A guard
     * in a comment, an echo or a quoted string does not count.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function isReservation(array $step): bool
    {
        return $this->runsInRoot($step)
            && preg_match(self::RESERVATION, $this->withoutComments($this->run($step))) === 1;
    }

    /**
     * True when the step runs in the workspace root: it has no `working-directory` (job and
     * workflow defaults are merged into the step beforehand) or sets exactly `.` or `./`.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function runsInRoot(array $step): bool
    {
        return !array_key_exists('working-directory', $step)
            || in_array($step['working-directory'], ['.', './'], true);
    }

    /**
     * Removes comment lines and trailing ` # ...` comments of a shell script. A `#` inside a
     * single or double quoted string is text, not a comment, and is kept.
     */
    private function withoutComments(string $run): string
    {
        return (string) preg_replace_callback(
            '/\'[^\']*\'|"(?:[^"\\\\]|\\\\.)*"|(^|[ \t])#[^\n]*/m',
            static fn (array $match): string => $match[1] ?? $match[0],
            $run,
        );
    }

    /**
     * A non-checkout step invalidates the evidence when it writes into trusted/ through
     * `with.path` or when its run block names the trusted path other than as the argument of
     * an interpreter (`cp evil.sh trusted/ci.sh`, `rm -rf trusted`).
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function invalidatesTrusted(array $step): bool
    {
        return $this->writesTrusted($step) || $this->runTouchesTrusted($this->run($step));
    }

    private function runTouchesTrusted(string $run): bool
    {
        $reference = sprintf(
            '(?:\$\{?GITHUB_WORKSPACE\}?/|(?<![\w./-])(?:\./)?)%s(?:/|(?![\w.-]))',
            preg_quote(self::TRUSTED_DIRECTORY, '#'),
        );
        $argument = sprintf(
            '#(?<![\w.-])(?:%s)[ \t]+["\']?%s#',
            self::TRUSTED_RUN_INTERPRETERS,
            $reference,
        );
        $code = (string) preg_replace($argument, '', $this->withoutComments($run));

        return preg_match(sprintf('#%s#', $reference), $code) === 1;
    }

    /**
     * A step may execute from trusted/ only under exactly the condition of the verified
     * checkout (so it never runs when the checkout or reservation was skipped), and never
     * after a failure.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     */
    private function trustedApplies(array $step, array $evidence): bool
    {
        $condition = $this->condition($step);

        return $this->runsInRoot($step)
            && $evidence['verified'] !== null
            && $evidence['verified'] === $condition
            && preg_match(self::STATUS_FUNCTIONS, $condition) !== 1;
    }

    /**
     * The condition a step's evidence holds under, or null when the step can fail without
     * stopping the job or its condition could have another value at a later step.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param list<string> $earlier
     */
    private function guard(array $step, array $earlier): ?string
    {
        $continue = $step['continue-on-error'] ?? false;
        $condition = $this->condition($step);
        $fails = $continue === false || $continue === 'false';

        return $fails && $this->stableCondition($condition, $earlier) ? $condition : null;
    }

    /**
     * True when the condition reads only stable contexts, `steps.<id>` only of earlier steps,
     * and calls only pure functions, so it has the same value at every later step.
     *
     * @param list<string> $earlier
     */
    private function stableCondition(string $condition, array $earlier): bool
    {
        $code = (string) preg_replace("/'(?:[^']|'')*'/", "''", $condition);
        preg_match_all('/(?<![\w.-])([A-Za-z_][\w-]*)(?=[.\[])/', $code, $contexts);
        preg_match_all('/(?<![\w.-])steps\.([\w-]+)/', $code, $steps);
        preg_match_all('/([A-Za-z_][\w-]*)\(/', $code, $functions);

        return array_diff($contexts[1], self::STABLE_CONTEXTS) === []
            && array_diff($functions[1], self::STABLE_FUNCTIONS) === []
            && array_diff($steps[1], array_filter($earlier)) === []
            && !str_contains($code, 'steps[');
    }

    /**
     * The normalised `if:` of a step: '' when absent, without `${{ }}` and without white space
     * outside string literals (a literal keeps its spaces, so 'a b' and 'ab' stay different).
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function condition(array $step): string
    {
        $if = $step['if'] ?? '';
        $text = is_string($if) ? $if : var_export($if, true);
        $text = (string) preg_replace('/(\'(?:[^\']|\'\')*\')|\s+/', '$1', $text);

        return (string) preg_replace('/^\$\{\{(.*)\}\}$/', '$1', $text);
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function writesTrusted(array $step): bool
    {
        return $this->pathMatches($step, self::TRUSTED_PATH);
    }

    /**
     * Only a checkout into exactly the trusted root can provide the evidence; a checkout into a
     * descendant (`trusted/sub`) leaves the rest of trusted/ as it was.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function writesTrustedRoot(array $step): bool
    {
        return $this->pathMatches($step, self::TRUSTED_ROOT_PATH);
    }

    /**
     * True when the checkout path provably cannot touch trusted/: a relative path that is not
     * the workspace root, has no `..` component, no expression or variable and does not start
     * in trusted/. The evidence then stays as it was.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function checksOutDisjoint(array $step): bool
    {
        $with = $step['with'] ?? null;
        $path = is_array($with) ? ($with['path'] ?? '') : '';
        if (!is_string($path) || $path === '' || preg_match('#^/|\$#', $path) === 1) {
            return false;
        }
        $parts = explode('/', trim((string) preg_replace('#^\./#', '', $path), '/'));

        return !in_array($parts[0], ['', '.', self::TRUSTED_DIRECTORY], true)
            && !in_array('..', $parts, true);
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function pathMatches(array $step, string $pattern): bool
    {
        $with = $step['with'] ?? null;
        $path = is_array($with) ? ($with['path'] ?? '') : '';

        return is_string($path) && preg_match($pattern, $path) === 1;
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     *
     * @return list<string>
     */
    private function stepProblems(array $step, string $defaultShell, bool $trusted): array
    {
        $problems = [];
        if ($this->checkoutKeepsCredentials($step)) {
            $problems[] = 'actions/checkout without persist-credentials: false';
        }
        if ($this->trustedCheckoutIsForeign($step)) {
            $problems[] = 'checkout into trusted/ is not the default branch of this repository';
        }
        if ($this->runsUntrustedCode($step, $trusted)) {
            $problems[] = 'privileged job runs untrusted code: ' . $this->describe($step);
        }
        $shell = $this->customShell($step, $defaultShell);
        if ($shell !== '') {
            $problems[] = 'privileged job runs untrusted code: custom shell ' . $shell;
        }

        return $problems;
    }

    /**
     * Only the built-in shell names are accepted: anything else (`bash ci.sh {0}`) runs a
     * command line that may point into the pull request.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function customShell(array $step, string $defaultShell): string
    {
        if (!isset($step['run'])) {
            return '';
        }
        $shell = $defaultShell;
        if (array_key_exists('shell', $step)) {
            $declared = $step['shell'];
            $shell = is_string($declared) ? $declared : '(not a string)';
        }

        return in_array($shell, self::BUILTIN_SHELLS, true) ? '' : $shell;
    }

    /**
     * A checkout into trusted/ must be the default branch of this repository.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function trustedCheckoutIsForeign(array $step): bool
    {
        $with = $step['with'] ?? null;
        if (!$this->usesAny($step, ['actions/checkout']) || !is_array($with)) {
            return false;
        }
        if (!$this->writesTrusted($step)) {
            return false;
        }

        return !$this->isExpression($with['repository'] ?? null, 'github.repository')
            || !$this->isExpression($with['ref'] ?? null, 'github.event.repository.default_branch');
    }

    /**
     * True when the value is absent or is exactly the given expression.
     */
    private function isExpression(array|string|int|float|bool|null $value, string $expected): bool
    {
        if ($value === null) {
            return true;
        }
        $normalized = is_string($value) ? preg_replace('/\s+/', '', $value) : '';

        return $normalized === '${{' . $expected . '}}';
    }

    /**
     * @param array<array-key, array|scalar|null> $node
     */
    private function referencesPrivilegedCredential(array $node): bool
    {
        $text = $this->text($node);
        $secrets = sprintf(
            '/secrets\s*(?:\.\s*|\[\s*[\'"])(?:%s)\b/i',
            implode('|', self::PRIVILEGED_SECRETS),
        );
        if (preg_match($secrets, $text) === 1) {
            return true;
        }
        foreach (self::TOKEN_ACTIONS as $action) {
            if (str_contains($text, $action)) {
                return true;
            }
        }

        return false;
    }

    /**
     * `toJSON(secrets)`, `secrets[matrix.x]` and `secrets: inherit` expose secrets by name the
     * checker cannot see.
     *
     * @param array<array-key, array|scalar|null> $node
     */
    private function accessesSecretsAggregate(array $node): bool
    {
        if (($node['secrets'] ?? null) === 'inherit') {
            return true;
        }
        preg_match_all('/\$\{\{(.*?)\}\}/s', $this->text($node), $matches);
        foreach ($matches[1] as $expression) {
            $rest = (string) preg_replace(self::LITERAL_SECRET_ACCESS, '', $expression);
            $rest = (string) preg_replace("/'(?:[^']|'')*'/", "''", $rest);
            if (preg_match('/\bsecrets\b/i', $rest) === 1) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param array<array-key, array|scalar|null> $node
     */
    private function text(array $node): string
    {
        $parts = [];
        array_walk_recursive(
            $node,
            static function (string|int|float|bool|null $value) use (&$parts): void {
                $parts[] = (string) $value;
            },
        );

        return implode("\n", $parts);
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function runsUntrustedCode(array $step, bool $trusted): bool
    {
        if ($this->usesAny($step, self::UNTRUSTED_USES)) {
            return true;
        }
        if ($this->usesUntrustedLocalAction($step, $trusted)) {
            return true;
        }

        return $this->runsUntrustedCommand($this->run($step), $trusted);
    }

    /**
     * A local action (`uses: ./...`) runs code from the checkout. Only the default branch copy
     * in TRUSTED_DIRECTORY is accepted.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function usesUntrustedLocalAction(array $step, bool $trusted): bool
    {
        $uses = $this->uses($step);
        if (!str_starts_with($uses, './')) {
            return false;
        }
        if (!$trusted) {
            return true;
        }
        $trusted = sprintf('#^\./%s/(?!.*\.\.)#', preg_quote(self::TRUSTED_DIRECTORY, '#'));

        return preg_match($trusted, $uses) !== 1;
    }

    private function runsUntrustedCommand(string $run, bool $trusted): bool
    {
        $run = $this->maskPrinted($run);
        if ($this->hasTraversalOrFindExec($run)) {
            return true;
        }
        $run = $this->normalizeAbsoluteCommands($run);
        $run = $this->maskTrusted($run, $trusted);
        $commands = sprintf(
            '/%s(?:%s)\b/m',
            self::COMMAND_START,
            implode('|', self::UNTRUSTED_COMMANDS),
        );
        $interpreters = sprintf(
            '/%s(?:%s)[ \t]+(?!["\']?%s)\S/m',
            self::COMMAND_START,
            implode('|', self::INTERPRETERS),
            self::TRUSTED_PLACEHOLDER,
        );

        return preg_match($commands, $run) === 1
            || preg_match($interpreters, $run) === 1
            || preg_match('#(?:^|[\s;&|(`"\'])\./\S#m', $run) === 1
            || preg_match(self::UNTRUSTED_PATHS, $run) === 1;
    }

    /**
     * A `..` path component is untrusted even below the trusted directory, and `find -exec`
     * spawns commands the denylist cannot see.
     */
    private function hasTraversalOrFindExec(string $run): bool
    {
        return preg_match('#(?:^|[/\s"\'=:])\.\.(?=/|[\s"\';&|)]|$)#m', $run) === 1
            || preg_match('/\bfind\b[^\n]*\s-exec(?:dir)?\b/', $run) === 1;
    }

    /**
     * Replaces every printed argument with `""`, so a message such as
     * `echo "please make a backup"` is not taken for a `make` command. The run block is scanned
     * left to right and every other quoted string is kept as a whole, so an `echo` inside a
     * quoted string (`echo "echo '$(make build)'"`) is never taken for a top-level one.
     */
    private function maskPrinted(string $run): string
    {
        do {
            $previous = $run;
            $run = (string) preg_replace_callback(
                self::PRINTED_ARGUMENT,
                static fn (array $match): string => ($match[1] ?? '') === ''
                    ? $match[0]
                    : $match[1] . '""',
                $run,
            );
        } while ($run !== $previous);

        return $run;
    }

    /**
     * `/bin/bash ci.sh` and `/usr/bin/env python x` run the command named by the basename.
     * Quotes and backslashes are removed as the shell removes them, so `"/bin/bash" ci.sh`,
     * `/bin/ba"sh" ci.sh` and `ba\sh ci.sh` are matched as `bash ci.sh`. A quote that opens a
     * word is removed only at a command position (line start or after `;`, `&`, `|`, `(` or a
     * backtick), so a quoted argument such as `echo "make a backup"` is not taken for a command.
     * A quote that opens an absolute path is removed too, so `sudo "/bin/bash" ci.sh` matches.
     */
    private function normalizeAbsoluteCommands(string $run): string
    {
        $run = (string) preg_replace('/(?:^|(?<=[;&|(`]))([ \t]*)["\']+/m', '$1', $run);
        $run = (string) preg_replace('/(?<=[^\s;&|(`])["\'\\\\]+/', '', $run);
        $names = array_filter(self::INTERPRETERS, static fn (string $name): bool => $name !== '\.');
        $pattern = sprintf(
            '#(?<![\w.}\)~-])(?:["\']?(?:/[\w.+-]+)+/)?(%s)(?![\w-])#',
            implode('|', [...$names, ...self::UNTRUSTED_COMMANDS]),
        );

        return (string) preg_replace($pattern, '$1', $run);
    }

    /**
     * Masks trusted/ paths only when the job proved that trusted/ holds the default branch.
     */
    private function maskTrusted(string $run, bool $trusted): string
    {
        if (!$trusted) {
            return $run;
        }
        $prefix = '(?:\$\{?GITHUB_WORKSPACE\}?/|(?<![\w./-])(?:\./)?)';
        $rest = '(?![^\s"\'`;&|()]*\.\.)[^\s"\'`;&|()]*';
        $pattern = sprintf('#%s%s/%s#', $prefix, preg_quote(self::TRUSTED_DIRECTORY, '#'), $rest);

        return (string) preg_replace($pattern, self::TRUSTED_PLACEHOLDER, $run);
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function checkoutKeepsCredentials(array $step): bool
    {
        if (!$this->usesAny($step, ['actions/checkout'])) {
            return false;
        }
        $with = $step['with'] ?? [];
        $value = is_array($with) ? ($with['persist-credentials'] ?? true) : true;

        return $value !== false && $value !== 'false';
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     * @param list<string> $needles
     */
    private function usesAny(array $step, array $needles): bool
    {
        foreach ($needles as $needle) {
            if (str_contains($this->uses($step), $needle)) {
                return true;
            }
        }

        return false;
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function describe(array $step): string
    {
        $uses = $this->uses($step);

        return $uses === '' ? 'run step' : $uses;
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function uses(array $step): string
    {
        $uses = $step['uses'] ?? '';

        return is_string($uses) ? $uses : '';
    }

    /**
     * @param array<array-key, array|scalar|null> $step
     */
    private function run(array $step): string
    {
        $run = $step['run'] ?? '';

        return is_string($run) ? $run : '';
    }

    /**
     * The steps of a job, each with the job's `defaults.run.working-directory` unless it sets
     * its own, so a reservation that checks `trusted` from another directory is recognised as
     * one that does not guard the workspace's trusted/.
     *
     * @param array<array-key, array|scalar|null> $job
     *
     * @return list<array<array-key, array|scalar|null>>
     */
    private function stepsInDirectory(array $job): array
    {
        $defaults = $job['defaults'] ?? null;
        $run = is_array($defaults) ? ($defaults['run'] ?? null) : null;
        if (!is_array($run) || !array_key_exists('working-directory', $run)) {
            return $this->steps($job);
        }

        $directory = ['working-directory' => $run['working-directory']];

        return array_map(static fn (array $step): array => $step + $directory, $this->steps($job));
    }

    /**
     * @param array<array-key, array|scalar|null> $job
     *
     * @return list<array<array-key, array|scalar|null>>
     */
    private function steps(array $job): array
    {
        $steps = $job['steps'] ?? [];

        return array_values(array_filter(is_array($steps) ? $steps : [], 'is_array'));
    }
}
