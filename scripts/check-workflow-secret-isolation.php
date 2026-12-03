<?php

declare(strict_types=1);

/**
 * Fails when a pull_request workflow mixes privileged credentials with untrusted code.
 *
 * Usage: php scripts/check-workflow-secret-isolation.php [workflows-directory]
 */

require __DIR__ . '/../vendor/autoload.php';

use Symfony\Component\Yaml\Yaml;

/**
 * Write-capable credentials. A job that references one of them is privileged.
 * CODECOV_TOKEN is deliberately absent: it can only upload coverage reports to Codecov and
 * cannot write to the repository, so jobs that run tests with it stay unprivileged.
 */
const PRIVILEGED_SECRETS = [
    'VILNACRM_APP_PRIVATE_KEY',
    'VILNACRM_APP_ID',
    'GPG_PRIVATE_KEY',
    'GPG_PASSPHRASE',
];

const TOKEN_ACTIONS = ['actions/create-github-app-token', 'tibdex/github-app-token'];
const UNTRUSTED_USES = ['super-linter', 'setup-node', 'shivammathur/setup-php'];
const UNTRUSTED_RUN = '/(?:^|[\s;&|(`])(?:make|composer|npm|npx|yarn|docker)\b'
    . '|(?:^|[\s;&|(`])php |bin\/console|\.\/scripts/m';
const SECRET_WORDS = '/secrets\.|PASSPHRASE|TOKEN|SECRET|PASSWORD|PRIVATE_KEY/i';

function triggersOnPullRequest(array $workflow): bool
{
    $on = $workflow['on'] ?? $workflow[true] ?? [];
    $names = is_array($on) && !array_is_list($on) ? array_keys($on) : (array) $on;

    return array_intersect(['pull_request', 'pull_request_target'], $names) !== [];
}

function stepUses(array $step): string
{
    return (string) ($step['uses'] ?? '');
}

function isPrivileged(array $job): bool
{
    foreach ($job['steps'] ?? [] as $step) {
        foreach (TOKEN_ACTIONS as $action) {
            if (str_contains(stepUses($step), $action)) {
                return true;
            }
        }
    }
    $pattern = '/secrets\.(' . implode('|', PRIVILEGED_SECRETS) . ')\b/';

    return preg_match($pattern, (string) json_encode($job)) === 1;
}

function untrustedReason(array $step): ?string
{
    foreach (UNTRUSTED_USES as $needle) {
        if (str_contains(stepUses($step), $needle)) {
            return 'runs untrusted code via ' . stepUses($step);
        }
    }
    $run = (string) ($step['run'] ?? '');

    return preg_match(UNTRUSTED_RUN, $run) === 1 ? 'runs untrusted code in a run step' : null;
}

function secretEnvWrite(array $step): bool
{
    foreach (explode("\n", (string) ($step['run'] ?? '')) as $line) {
        if (str_contains($line, 'GITHUB_ENV') && preg_match(SECRET_WORDS, $line) === 1) {
            return true;
        }
    }

    return false;
}

function checkoutKeepsCredentials(array $step): bool
{
    if (!str_contains(stepUses($step), 'actions/checkout')) {
        return false;
    }
    $value = $step['with']['persist-credentials'] ?? true;

    return $value !== false && $value !== 'false';
}

/** @return list<string> */
function jobProblems(array $job): array
{
    $privileged = isPrivileged($job);
    $problems = [];
    foreach ($job['steps'] ?? [] as $step) {
        if (checkoutKeepsCredentials($step)) {
            $problems[] = 'actions/checkout without persist-credentials: false';
        }
        $reason = $privileged ? untrustedReason($step) : null;
        if ($reason !== null) {
            $problems[] = 'privileged job ' . $reason;
        }
        if ($privileged && secretEnvWrite($step)) {
            $problems[] = 'privileged job writes a secret to $GITHUB_ENV';
        }
    }

    return array_values(array_unique($problems));
}

/** @return list<string> */
function fileProblems(string $file): array
{
    $workflow = Yaml::parseFile($file);
    if (!is_array($workflow) || !triggersOnPullRequest($workflow)) {
        return [];
    }
    $problems = [];
    foreach ($workflow['jobs'] ?? [] as $name => $job) {
        foreach (jobProblems((array) $job) as $problem) {
            $problems[] = basename($file) . ':' . $name . ': ' . $problem;
        }
    }

    return $problems;
}

function main(array $argv): int
{
    $dir = rtrim($argv[1] ?? __DIR__ . '/../.github/workflows', '/');
    $files = array_merge(glob($dir . '/*.yml') ?: [], glob($dir . '/*.yaml') ?: []);
    $problems = [];
    foreach ($files as $file) {
        $problems = array_merge($problems, fileProblems($file));
    }
    foreach ($problems as $problem) {
        fwrite(STDERR, $problem . PHP_EOL);
    }
    if ($problems === []) {
        echo '[OK] Workflow secret isolation: ' . count($files) . " files checked\n";
    }

    return $problems === [] ? 0 : 1;
}

exit(main($argv));
