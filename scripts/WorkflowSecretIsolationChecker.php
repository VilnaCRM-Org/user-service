<?php

declare(strict_types=1);

namespace App\Tools;

use Symfony\Component\Yaml\Yaml;

/**
 * Fails when a pull_request workflow mixes privileged credentials with untrusted code (#478).
 */
final class WorkflowSecretIsolationChecker
{
    private const PULL_REQUEST_EVENTS = ['pull_request', 'pull_request_target'];

    public function __construct(private readonly WorkflowJobInspector $inspector)
    {
    }

    public function run(string $directory): int
    {
        $files = $this->workflowFiles(rtrim($directory, '/'));
        $problems = [];
        foreach ($files as $file) {
            $problems = [...$problems, ...$this->fileProblems($file)];
        }
        foreach ($problems as $problem) {
            fwrite(STDERR, $problem . PHP_EOL);
        }
        if ($problems !== []) {
            return 1;
        }
        echo sprintf("[OK] Workflow secret isolation: %d files checked\n", count($files));

        return 0;
    }

    /**
     * @return list<string>
     */
    private function workflowFiles(string $directory): array
    {
        $yml = glob($directory . '/*.yml');
        $yaml = glob($directory . '/*.yaml');

        return [...($yml === false ? [] : $yml), ...($yaml === false ? [] : $yaml)];
    }

    /**
     * @return list<string>
     */
    private function fileProblems(string $file): array
    {
        $workflow = Yaml::parseFile($file);
        if (!is_array($workflow) || !$this->triggersOnPullRequest($workflow)) {
            return [];
        }
        $jobs = $workflow['jobs'] ?? [];
        $problems = [];
        foreach (is_array($jobs) ? $jobs : [] as $name => $job) {
            foreach ($this->inspector->problems((array) $job) as $problem) {
                $problems[] = sprintf('%s:%s: %s', basename($file), $name, $problem);
            }
        }

        return $problems;
    }

    /**
     * @param array<array-key, mixed> $workflow
     */
    private function triggersOnPullRequest(array $workflow): bool
    {
        $on = $workflow['on'] ?? $workflow[true] ?? [];
        $events = is_array($on) && !array_is_list($on) ? array_keys($on) : (array) $on;

        return array_intersect(self::PULL_REQUEST_EVENTS, $events) !== [];
    }
}
