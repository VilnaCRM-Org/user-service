<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Tracks the evidence that trusted/ holds the default branch inside a privileged job (#478).
 */
final class WorkflowTrustedPathInspector
{
    /**
     * The only directory whose files a privileged workflow_run job may execute. It holds a
     * separate checkout of the default branch (path: trusted), not the pull request's files, so
     * its scripts are as trusted as the workflow definition itself. A path with `..` is never
     * accepted, and a pull request that ships this path is rejected by the workflow.
     */
    public const TRUSTED_DIRECTORY = 'trusted';
    public const NO_EVIDENCE = ['root' => false, 'reserved' => null, 'verified' => null];
    /**
     * The spellings of the workspace root before a path: a shell variable or expression that
     * expands to it, then `/`, or a bare or `./` start of a word.
     */
    public const WORKSPACE_ROOT
        = '(?:' . self::WORKSPACE_EXPANSION . '["\']?/+(?:\./+)*|(?<![\w./-])(?:\./+)*)';
    private const TRUSTED_PATH = '#^(?:\./)?trusted(?:/|$)#';
    private const TRUSTED_ROOT_PATH = '#^(?:\./)?trusted/?$#';
    /**
     * What may follow `trusted` for a run step to touch the directory itself: the end of the
     * script, white space, a shell operator or quote, a glob (`trusted*`) or the start of a
     * brace or `$` expansion (`trusted{,x}`, `trusted$x`). Any other character, a comma or `}`
     * included, continues a different file name (`trusted-status.txt`, `trusted,x}.txt`),
     * which leaves trusted/ alone.
     */
    private const TOKEN_END = '(?=[\s;&|()<>`"\'*?[{$]|\z)';
    /**
     * A brace expansion with `trusted` or `trusted/...` as one of its comma-separated members
     * (`{trusted,x}`, `{x,trusted}/ci.sh`). Bash expands braces only with a comma inside, so
     * `{trusted}` stays a literal name.
     */
    private const BRACE_MEMBER = '\{(?=[^\s{}]*,[^\s{}]*\})(?:[^\s{},]*,)*%s(?:/[^\s{},]*)?[,}]';
    private const WORKSPACE_EXPANSION
        = '(?:\$\{?(?:PWD|GITHUB_WORKSPACE)\}?|\$\{\{\s*github\.workspace\s*\}\}|~\+)';
    private const TRUSTED_RUN_INTERPRETERS = 'bash|sh|zsh|python3?|node|perl|ruby|source|\.';
    /**
     * A run block that consists only of the guard
     * `if [ -e trusted ] || [ -L trusted ]; then [echo "..."]; exit 1; fi`, so it fails when the
     * pull request already ships the trusted path or a symlink there. Text that only prints or
     * quotes the guard is not at the start of the script and does not count, and nothing but
     * white space (comments are removed beforehand) may follow `fi`, so `fi &` (a background
     * job), `fi || true` or a later command such as `mkdir trusted` gives no evidence.
     * The optional message holds no backslash, `$` or backtick, so it cannot hide the guard, and
     * a `;` or a newline must separate it from `exit 1` (`echo "x" exit 1` only prints). Inside
     * a command only spaces and tabs count, so a newline cannot split `exit` from `1`.
     */
    private const RESERVATION = '#\A\s*
        if[ \t]+\[[ \t]+-e[ \t]+trusted[ \t]+\][ \t]+\|\|[ \t]+\[[ \t]+-L[ \t]+trusted[ \t]+\]
        [ \t]*;[ \t]*then(?:[ \t]+|[ \t]*\n\s*)
        (?:echo[ \t]+"[^"\n\\\\$`]*"(?:[ \t]*;\s*|[ \t]*\n\s*))?
        exit[ \t]+1(?:[ \t]*;\s*|[ \t]*\n\s*)fi[ \t]*;?\s*\z#x';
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
     * The `github` properties that keep their value for the whole job. `github.action`,
     * `github.action_path`, `github.action_ref`, `github.action_repository` and
     * `github.action_status` change from step to step, so they are not listed.
     */
    private const STABLE_GITHUB_PROPERTIES = [
        'event', 'event_name', 'event_path', 'ref', 'ref_name', 'ref_type', 'ref_protected', 'sha',
        'repository', 'repository_id', 'repository_owner', 'repository_owner_id', 'repositoryUrl',
        'run_id', 'run_number', 'run_attempt', 'actor', 'actor_id', 'triggering_actor',
        'workflow', 'workflow_ref', 'workflow_sha', 'head_ref', 'base_ref', 'job', 'server_url',
        'api_url', 'graphql_url', 'retention_days', 'secret_source', 'token', 'workspace',
    ];
    /**
     * Pure expression functions. Any other function, such as hashFiles() (reads the work tree)
     * or a status function (`!success()` turns true after a failure), can change its value
     * between steps.
     */
    private const STABLE_FUNCTIONS = [
        'contains', 'startsWith', 'endsWith', 'format', 'join', 'toJSON', 'fromJSON',
    ];

    public function __construct(
        private readonly WorkflowRegex $regex,
        private readonly WorkflowDirectoryChangeInspector $directories,
    ) {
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
    public function trustedEvidence(array $step, array $evidence, array $earlier): array
    {
        if ($this->isReservation($step)) {
            return [...$evidence, 'root' => true, 'reserved' => $this->guard($step, $earlier)];
        }
        if (!$this->usesAny($step, ['actions/checkout'])) {
            return $this->afterOtherStep($step, $evidence);
        }
        if (!$this->writesTrustedRoot($step)) {
            return $this->keepsEvidence($step, $evidence)
                ? [...$evidence, 'root' => true]
                : self::ROOT_WRITTEN;
        }
        $guard = $this->trustedCheckoutIsForeign($step) ? null : $this->guard($step, $earlier);
        $reserved = !$evidence['root'] || $evidence['reserved'] === $guard;

        return [...$evidence, 'verified' => $reserved ? $guard : null];
    }

    /**
     * A step may execute from trusted/ only under exactly the condition of the verified
     * checkout (so it never runs when the checkout or reservation was skipped), and never
     * after a failure. A step that itself writes into trusted/ (`cp evil.sh trusted/ci.sh;
     * bash trusted/ci.sh`) gets no exemption either, nor does a step that changes directory or
     * redefines the workspace root (`cd subdir; bash trusted/ci.sh`).
     *
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     */
    public function trustedApplies(array $step, array $evidence): bool
    {
        return $this->runsInRoot($step)
            && !$this->invalidatesTrusted($step)
            && !$this->changesDirectory($step)
            && $this->verifiedUnderCondition($step, $evidence);
    }

    /**
     * A checkout into trusted/ must be the default branch of this repository.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    public function trustedCheckoutIsForeign(array $step): bool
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
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     */
    private function verifiedUnderCondition(array $step, array $evidence): bool
    {
        $condition = $this->condition($step);

        return $evidence['verified'] !== null
            && $evidence['verified'] === $condition
            && !$this->regex->matches(self::STATUS_FUNCTIONS, $condition);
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
            && $this->regex->matches(
                self::RESERVATION,
                $this->withoutComments($this->run($step)),
            );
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
     * True when the run block, comments aside, can change the working directory (`cd`, `pushd`,
     * `popd`, `shopt -s autocd`) or redefine the root (`PWD`, `OLDPWD`, `GITHUB_WORKSPACE`,
     * `HOME`, `CDPATH` assignments, or such a key in the step's `env`). `working-directory`
     * only sets where the block starts, so such a step gets no trusted-path exemption.
     *
     * @param array<array-key, array|scalar|null> $step
     */
    private function changesDirectory(array $step): bool
    {
        return $this->directories->changes(
            $this->withoutComments($this->run($step)),
            $step['env'] ?? null,
        );
    }

    /**
     * Removes comment lines and trailing ` # ...` comments of a shell script. A `#` inside a
     * single or double quoted string is text, not a comment, and is kept.
     */
    private function withoutComments(string $run): string
    {
        return $this->regex->replaceCallback(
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

    /**
     * True when the run block names the trusted path other than as the script of an
     * interpreter. The workspace root may be spelled `./`, `$PWD/`, `${PWD}/`, `~+/`,
     * `$GITHUB_WORKSPACE/`, `${GITHUB_WORKSPACE}/` or `${{ github.workspace }}/` (also inside
     * quotes), so every spelling is one reference. Only the value-less shell flags `-e`, `-u`,
     * `-x` and `-v` (also combined, `bash -eu trusted/x.sh`) may come before the script, since
     * an option with a value (`node -r trusted/x.js evil.js`) would hide the script it runs.
     */
    private function runTouchesTrusted(string $run): bool
    {
        $reference = sprintf(
            '(?:%1$s%2$s(?:/|%3$s)|%4$s)',
            self::WORKSPACE_ROOT,
            preg_quote(self::TRUSTED_DIRECTORY, '#'),
            self::TOKEN_END,
            sprintf(self::BRACE_MEMBER, '(?:\./)?' . preg_quote(self::TRUSTED_DIRECTORY, '#')),
        );
        $argument = sprintf(
            '#(?<![\w.-])(?:%s)[ \t]++(?:-[euxv]++[ \t]++)*+["\']?%s#',
            self::TRUSTED_RUN_INTERPRETERS,
            $reference,
        );
        $code = $this->regex->replace($argument, '', $this->withoutComments($run));

        return $this->regex->matches(sprintf('#%s#', $reference), $code);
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
     * True when the condition reads only stable contexts and job-invariant `github` properties,
     * `steps.<id>` only of earlier steps, and calls only pure functions, so it has the same
     * value at every later step.
     *
     * @param list<string> $earlier
     */
    private function stableCondition(string $condition, array $earlier): bool
    {
        $code = $this->regex->replace("/'(?:[^']|'')*'/", "''", $condition);
        $contexts = $this->regex->groups('/(?<![\w.-])([A-Za-z_][\w-]*)(?=[.\[])/', $code)[1] ?? [];
        $functions = $this->regex->groups('/([A-Za-z_][\w-]*)\(/', $code)[1] ?? [];
        $pure = array_diff($functions, self::STABLE_FUNCTIONS) === [];

        return $this->contextsAreStable($contexts, $code) && $pure
            && $this->stepsAreEarlier($code, $earlier) && $this->githubIsStable($code);
    }

    /**
     * True when every context read is a stable one and is read through a property. A whole
     * context (`toJSON(github)`, `toJSON(steps)`) also holds the values that change between
     * steps, such as `github.action`, so a bare context name is rejected; only the literals
     * `true`, `false` and `null` may stand alone.
     *
     * @param list<string> $contexts
     */
    private function contextsAreStable(array $contexts, string $code): bool
    {
        $bare = '/(?<![\w.-])(?!(?:true|false|null)(?![\w-]))[A-Za-z_][\w-]*(?![\w.\[(-])/i';

        return array_diff($contexts, self::STABLE_CONTEXTS) === []
            && !$this->regex->matches($bare, $code);
    }

    /**
     * True when the condition reads `steps.<id>` only of earlier steps; bracket access
     * (`steps['id']`) hides the step id and an object filter (`steps.*`) reads every step, so both
     * are rejected.
     *
     * @param list<string> $earlier
     */
    private function stepsAreEarlier(string $code, array $earlier): bool
    {
        $steps = $this->regex->groups('/(?<![\w.-])steps\.([\w-]+)/', $code)[1] ?? [];
        $accesses = $this->regex->groups('/(?<![\w.-])steps\./', $code)[0] ?? [];

        return array_diff($steps, array_filter($earlier)) === []
            && count($steps) === count($accesses)
            && !$this->regex->matches('/(?<![\w.-])steps\[/', $code);
    }

    /**
     * True when the condition reads only job-invariant `github` properties; bracket access
     * (`github['action']`) hides the property name and an object filter (`github.*`) reads every
     * property, so both are rejected. A filter below a stable property
     * (`github.event.commits.*.id`) stays allowed.
     */
    private function githubIsStable(string $code): bool
    {
        $properties = $this->regex->groups('/(?<![\w.-])github\.([A-Za-z_][\w-]*)/i', $code)[1]
            ?? [];
        $accesses = $this->regex->groups('/(?<![\w.-])github\./i', $code)[0] ?? [];

        return count($properties) === count($accesses)
            && array_udiff($properties, self::STABLE_GITHUB_PROPERTIES, 'strcasecmp') === []
            && !$this->regex->matches('/(?<![\w.-])github\[/i', $code);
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
        $text = $this->regex->replace('/(\'(?:[^\']|\'\')*\')|\s+/', '$1', $text);

        return $this->regex->replace('/^\$\{\{(.*)\}\}$/', '$1', $text);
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
     * A step that names trusted/ resets the evidence. Any other step but the app-token action
     * may still have written the workspace, a symlink included (`ln -s "$GITHUB_WORKSPACE"
     * other`), so it marks the workspace as written; so does a guard step with commands after
     * the guard, which is not a reservation.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     *
     * @return array{root: bool, reserved: ?string, verified: ?string}
     */
    private function afterOtherStep(array $step, array $evidence): array
    {
        if ($this->invalidatesTrusted($step)) {
            return self::ROOT_WRITTEN;
        }

        return $this->usesAny($step, ['actions/create-github-app-token'])
            ? $evidence
            : [...$evidence, 'root' => true];
    }

    /**
     * A checkout into a disjoint path keeps the evidence only while nothing untrusted can be in
     * the workspace: after a root checkout, an earlier disjoint checkout or any other step that
     * may write files, the path could be a symlink to trusted/ (`other -> trusted`), which
     * actions/checkout follows. The kept evidence then marks the workspace as written.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param array{root: bool, reserved: ?string, verified: ?string} $evidence
     */
    private function keepsEvidence(array $step, array $evidence): bool
    {
        return !$evidence['root'] && $this->checksOutDisjoint($step);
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
        if (!is_string($path) || $path === '' || $this->regex->matches('#^/|\$#', $path)) {
            return false;
        }
        $parts = explode('/', trim($this->regex->replace('#^\./#', '', $path), '/'));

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

        return is_string($path) && $this->regex->matches($pattern, $path);
    }

    /**
     * True when the value is absent or is exactly the given expression.
     */
    private function isExpression(array|string|int|float|bool|null $value, string $expected): bool
    {
        if ($value === null) {
            return true;
        }
        $normalized = is_string($value) ? $this->regex->replace('/\s+/', '', $value) : '';

        return $normalized === '${{' . $expected . '}}';
    }

    /**
     * True when the action named before `@` is exactly one of the given identities, compared
     * case-insensitively, so `evil/actions/checkout-lookalike` is not `actions/checkout`.
     *
     * @param array<array-key, array|scalar|null> $step
     * @param list<string> $needles
     */
    private function usesAny(array $step, array $needles): bool
    {
        $identity = strtolower(explode('@', $this->uses($step), 2)[0]);

        return in_array($identity, $needles, true);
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
}
