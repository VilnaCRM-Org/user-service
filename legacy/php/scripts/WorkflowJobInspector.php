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
    private const LAUNCHERS = [
        'sudo', 'env', 'exec', 'command', 'nohup', 'time', 'xargs', 'nice', 'timeout', 'stdbuf',
    ];
    private const BUILTIN_SHELLS = ['bash', 'sh', 'pwsh', 'powershell', 'python', 'cmd'];
    private const LITERAL_SECRET_ACCESS
        = '/\bsecrets\s*(?:\.\s*[A-Za-z_][\w-]*|\[\s*([\'"])[\w-]+\1\s*\])/i';
    /**
     * A position where the shell reads a command word (group 1 is everything before it): a line
     * start or the character after `;`, `&`, `|`, `(`, `)` or a backtick, then the shell
     * keywords that are followed by a command (`then`, `else`, `elif`, `do`, `if`, `while`,
     * `until`, `!` and `{`), then the launchers with their arguments. Of a launcher's arguments
     * only options (`-n`, `--signal=KILL`, each with at most one unquoted value word), numeric
     * values (`5`, `10s`) and `NAME=value` assignments are skipped; the first other unquoted
     * word is the command itself, so a later quoted word is its argument. Every repetition is
     * atomic and starts with a different character (`-`, a digit, a letter followed by `=`), so
     * matching is linear: a long run of options cannot exhaust the backtracking limit.
     */
    private const EXECUTABLE_POSITION = '(?:^|(?<=[;&|()`]))(
        [ \t]*+(?:(?:then|else|elif|do|if|while|until|!|\{)[ \t]++)*+
        (?>(?:%s)[ \t]++(?>(?>-[^\s\'"]*+(?>[ \t]++[^\s\'"-][^\s\'"]*+)?+
        |\d[^\s\'"]*+|[A-Za-z_]\w*+=[^\s\'"]*+)[ \t]++)*+)*+
    )';
    private const COMMAND_START = '(?:^|[\s;&|()`])';

    /**
     * A quoted argument of `echo` or `printf` that the shell prints without running (group 1 is
     * the command and its earlier arguments): single quotes, or double quotes without `$(` or a
     * backtick, since command substitution runs. The other alternatives match an escaped
     * character or any other quoted string, which is kept as it is.
     */
    private const PRINTED_ARGUMENT = '/((?<![\w.\/-])(?:echo|printf)(?:[ \t]+(?:-\w+|""))*[ \t]+)
        (?:\'[^\'\n]*\'|"(?:[^"\\\\\n$`]|\\\\.|\$(?!\())*")
        |\\\\.|\'[^\']*\'|"(?:[^"\\\\]|\\\\.)*"/x';
    private const TRUSTED_PLACEHOLDER = 'TRUSTEDPATH';

    /**
     * PR-controlled paths: a bare or ./-prefixed scripts/, bin/ or vendor/ path, also below
     * $GITHUB_WORKSPACE. Paths inside TRUSTED_DIRECTORY are masked before this is applied.
     */
    private const UNTRUSTED_PATHS = '#(?<![\w./-])(?:\./)?' . self::PR_SCRIPT_DIRECTORIES
        . '|GITHUB_WORKSPACE\}?/' . self::PR_SCRIPT_DIRECTORIES . '#';
    private const PR_SCRIPT_DIRECTORIES = '(?:scripts|bin|vendor)/';

    public function __construct(
        private readonly WorkflowTrustedPathInspector $trusted,
        private readonly WorkflowExpressionExtractor $expressions,
        private readonly WorkflowRegex $regex,
    ) {
    }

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
        $evidence = WorkflowTrustedPathInspector::NO_EVIDENCE;
        $earlier = [];
        foreach ($this->stepsInDirectory($job) as $step) {
            $trusted = $this->trusted->trustedApplies($step, $evidence);
            $stepProblems = $this->stepProblems($step, $shell, $trusted);
            $problems = [...$problems, ...$stepProblems];
            $evidence = $this->trusted->trustedEvidence($step, $evidence, $earlier);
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
        if ($this->trusted->trustedCheckoutIsForeign($step)) {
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
     * A privileged secret counts only when an expression reads it (`${{ secrets.NAME }}` in any
     * field: `with`, `env`, `run`, `if`), so display text such as a step `name:` that merely
     * mentions it is no reference. A token action is matched against the `uses` values.
     *
     * @param array<array-key, array|scalar|null> $node
     */
    private function referencesPrivilegedCredential(array $node): bool
    {
        $secrets = sprintf(
            '/secrets\s*(?:\.\s*|\[\s*[\'"])(?:%s)\b/i',
            implode('|', self::PRIVILEGED_SECRETS),
        );
        $expressions = $this->expressions->withoutLiterals(
            implode("\n", $this->expressions->bodies($this->text($node))),
        );

        return $this->regex->matches($secrets, $expressions)
            || $this->usesTokenAction($node);
    }

    /**
     * @param array<array-key, array|scalar|null> $node
     */
    private function usesTokenAction(array $node): bool
    {
        $nodeUses = is_string($node['uses'] ?? null) ? [$node] : [];
        foreach ([...$nodeUses, ...$this->steps($node)] as $step) {
            if ($this->usesAny($step, self::TOKEN_ACTIONS)) {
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
        foreach ($this->expressions->bodies($this->text($node)) as $expression) {
            $rest = $this->regex->replace(self::LITERAL_SECRET_ACCESS, '', $expression);
            $rest = $this->regex->replace("/'(?:[^']|'')*'/", "''", $rest);
            if ($this->regex->matches('/\bsecrets\b/i', $rest)) {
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
        $directory = preg_quote(WorkflowTrustedPathInspector::TRUSTED_DIRECTORY, '#');
        $trusted = sprintf('#^\./%s/(?!.*\.\.)#', $directory);

        return !$this->regex->matches($trusted, $uses);
    }

    private function runsUntrustedCommand(string $run, bool $trusted): bool
    {
        $run = $this->maskPrinted($run);
        if ($this->hasTraversalOrFindExec($run)) {
            return true;
        }

        return $this->namesUntrustedCommand(
            $this->maskTrusted($this->normalizeAbsoluteCommands($run), $trusted),
        );
    }

    private function namesUntrustedCommand(string $run): bool
    {
        $commands = sprintf(
            '/%s(?:%s)\b/m',
            self::COMMAND_START,
            implode('|', self::UNTRUSTED_COMMANDS),
        );
        $interpreters = sprintf(
            '/%s(?:%s)[ \t]++(?:-[euxv]++[ \t]++)*+(?!["\']?%s)\S/m',
            self::COMMAND_START,
            implode('|', self::INTERPRETERS),
            self::TRUSTED_PLACEHOLDER,
        );

        return $this->regex->matches($commands, $run)
            || $this->regex->matches($interpreters, $run)
            || $this->regex->matches('#(?:^|[\s;&|(`"\'])\./\S#m', $run)
            || $this->regex->matches(self::UNTRUSTED_PATHS, $run);
    }

    /**
     * A `..` path component is untrusted even below the trusted directory, and `find -exec`
     * spawns commands the denylist cannot see.
     */
    private function hasTraversalOrFindExec(string $run): bool
    {
        return $this->regex->matches('#(?:^|[/\s"\'=:])\.\.(?=/|[\s"\';&|)]|$)#m', $run)
            || $this->regex->matches('/\bfind\b[^\n]*\s-exec(?:dir)?\b/', $run);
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
            $run = $this->regex->replaceCallback(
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
     * word is removed only at a command position (line start or after `;`, `&`, `|`, `(`, `)` or a
     * backtick), so a quoted argument such as `echo "make a backup"` is not taken for a command.
     * A quote that opens an absolute path is removed too, so `sudo "/bin/bash" ci.sh` matches, and
     * a whole quoted interpreter name is unquoted only in an executable position
     * (EXECUTABLE_POSITION: a command position, after shell keywords such as `then` or `do`, or
     * after a launcher there with its options, assignments such as `env A=1` and numbers, where an
     * option may take one unquoted value such as `sudo -u root` or `nice -n 5`), so
     * `sudo "bash" ci.sh`, `sudo -u root "bash" ci.sh`, `env 'sh' x.sh` and
     * `if true; then "bash" ci.sh; fi` match while `grep 'bash' README.md` and
     * `nice -n 5 grep 'bash' README.md` do not.
     */
    private function normalizeAbsoluteCommands(string $run): string
    {
        $names = array_filter(self::INTERPRETERS, static fn (string $name): bool => $name !== '\.');
        $names = [...$names, ...self::UNTRUSTED_COMMANDS];
        $quoted = sprintf(
            '/%s(["\'])(%s)\2(?=[\s;&|)`]|$)/mx',
            sprintf(self::EXECUTABLE_POSITION, implode('|', self::LAUNCHERS)),
            implode('|', $names),
        );
        $run = $this->regex->replace($quoted, '$1$3', $run);
        $run = $this->regex->replace('/(?:^|(?<=[;&|()`]))([ \t]*)["\']+/m', '$1', $run);
        $run = $this->regex->replace('/(?<=[^\s;&|()`])["\'\\\\]+/', '', $run);
        $run = $this->regex->replace('/\\\\(?=[A-Za-z_])/', '', $run);
        $pattern = sprintf(
            '#(?<![\w.}\)~-])(?:["\']?(?:/[\w.+-]+)+/)?(%s)(?![\w-])#',
            implode('|', $names),
        );

        return $this->regex->replace($pattern, '$1', $run);
    }

    /**
     * Masks trusted/ paths only when the job proved that trusted/ holds the default branch.
     */
    private function maskTrusted(string $run, bool $trusted): string
    {
        if (!$trusted) {
            return $run;
        }
        $prefix = WorkflowTrustedPathInspector::WORKSPACE_ROOT;
        $rest = '(?![^\s"\'`;&|()]*\.\.)[^\s"\'`;&|()]*';
        $directory = preg_quote(WorkflowTrustedPathInspector::TRUSTED_DIRECTORY, '#');
        $pattern = sprintf('#%s%s/%s#', $prefix, $directory, $rest);

        return $this->regex->replace($pattern, self::TRUSTED_PLACEHOLDER, $run);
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
     * Case-insensitive substring match: GitHub resolves `Actions/Checkout@v4` to the same action.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param list<string> $needles
     */
    private function usesAny(array $step, array $needles): bool
    {
        foreach ($needles as $needle) {
            if (stripos($this->uses($step), $needle) !== false) {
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
     * The steps of a job, each `run` step with the job's `defaults.run.working-directory` unless
     * it sets its own (a `uses` step ignores the default), so a reservation that checks
     * `trusted` from another directory is recognised as one that does not guard the workspace's
     * trusted/.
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

        return array_map(
            static fn (array $step): array => array_key_exists('run', $step)
                ? $step + $directory
                : $step,
            $this->steps($job),
        );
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
