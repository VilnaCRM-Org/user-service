<?php

declare(strict_types=1);

namespace App\Tools;

use Symfony\Component\Yaml\Yaml;

/**
 * Enforces the CI credential isolation rules of #478.
 *
 * pull_request and pull_request_target workflows are read-only. workflow_run workflows are
 * privileged and may not run code that comes from the pull request.
 */
final class WorkflowSecretIsolationChecker
{
    private const PULL_REQUEST_EVENTS = ['pull_request', 'pull_request_target'];
    private const WORKFLOW = '(workflow)';

    public function __construct(
        private readonly WorkflowJobInspector $inspector,
        private readonly WorkflowPermissionInspector $permissions,
        private readonly WorkflowEnvLeakInspector $envLeaks,
    ) {
    }

    public function run(string $directory): int
    {
        $files = $this->workflowFiles(rtrim($directory, '/'));
        if ($files === []) {
            fwrite(STDERR, sprintf('No workflow files found in %s' . PHP_EOL, $directory));

            return 1;
        }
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
        try {
            return $this->inspectedProblems($file);
        } catch (\RuntimeException $failure) {
            return [basename($file) . ': check failed: ' . $failure->getMessage()];
        }
    }

    /**
     * @return list<string>
     */
    private function inspectedProblems(string $file): array
    {
        $workflow = Yaml::parseFile($file);
        if (!is_array($workflow) || array_is_list($workflow)) {
            throw new \RuntimeException('workflow does not contain a mapping');
        }
        $events = $this->events($workflow);
        $problems = $this->envProblems($workflow);
        if (array_intersect(self::PULL_REQUEST_EVENTS, $events) !== []) {
            $problems = [...$problems, ...$this->readOnlyProblems($workflow)];
        }
        if (in_array('workflow_run', $events, true)) {
            $problems = [...$problems, ...$this->privilegedProblems($workflow)];
        }

        return array_map(
            static fn (string $problem): string => basename($file) . ':' . $problem,
            $problems,
        );
    }

    /**
     * Applies to every job of every workflow, whatever its trigger.
     *
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return list<string>
     */
    private function envProblems(array $workflow): array
    {
        $problems = [];
        foreach ($this->jobs($workflow) as $name => $job) {
            if ($this->envLeaks->leaks($workflow['env'] ?? null, $job)) {
                $problems[] = sprintf('%s: writes a secret to $GITHUB_ENV', $name);
            }
        }

        return $problems;
    }

    /**
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return list<string>
     */
    private function readOnlyProblems(array $workflow): array
    {
        $top = array_diff_key($workflow, ['jobs' => true]);
        $problems = $this->scoped(self::WORKFLOW, $this->nodeProblems($top));
        if (!array_key_exists('permissions', $workflow)) {
            $problems[] = self::WORKFLOW . ': pull_request workflow must declare permissions';
        }
        foreach ($this->jobs($workflow) as $name => $job) {
            $problems = [...$problems, ...$this->scoped($name, $this->nodeProblems($job))];
        }

        return $problems;
    }

    /**
     * @param array<array-key, array|scalar|null> $node
     *
     * @return list<string>
     */
    private function nodeProblems(array $node): array
    {
        $problems = $this->inspector->readOnlyProblems($node);
        if ($this->permissions->grantsContentsWrite($node['permissions'] ?? null)) {
            $problems[] = 'pull_request workflow grants contents: write';
        }
        if ($this->permissions->grantsPackagesWrite($node['permissions'] ?? null)) {
            $problems[] = 'pull_request workflow grants packages: write';
        }

        return $problems;
    }

    /**
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return list<string>
     */
    private function privilegedProblems(array $workflow): array
    {
        $problems = [];
        $shell = $this->inspector->defaultShell($workflow);
        foreach ($this->jobs($workflow) as $name => $job) {
            $job = $this->withDefaults($job, $workflow);
            $problems = [
                ...$problems,
                ...$this->scoped($name, $this->inspector->privilegedProblems($job, $shell)),
            ];
        }

        return $problems;
    }

    /**
     * Applies the workflow's `defaults.run` keys that the job does not set itself, as GitHub
     * does, so a workflow-level `working-directory` reaches the job's steps.
     *
     * @param array<array-key, array|scalar|null> $job
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return array<array-key, array|scalar|null>
     */
    private function withDefaults(array $job, array $workflow): array
    {
        $workflowDefaults = $workflow['defaults'] ?? null;
        $workflowRun = is_array($workflowDefaults) ? ($workflowDefaults['run'] ?? null) : null;
        if (!is_array($workflowRun)) {
            return $job;
        }

        return array_replace_recursive(['defaults' => ['run' => $workflowRun]], $job);
    }

    /**
     * @param list<string> $problems
     *
     * @return list<string>
     */
    private function scoped(string $scope, array $problems): array
    {
        return array_map(
            static fn (string $problem): string => sprintf('%s: %s', $scope, $problem),
            $problems,
        );
    }

    /**
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return array<string, array<array-key, array|scalar|null>>
     */
    private function jobs(array $workflow): array
    {
        $jobs = [];
        $declared = $workflow['jobs'] ?? [];
        foreach (is_array($declared) ? $declared : [] as $name => $job) {
            $jobs[(string) $name] = is_array($job) ? $job : [];
        }

        return $jobs;
    }

    /**
     * @param array<array-key, array|scalar|null> $workflow
     *
     * @return list<string>
     */
    private function events(array $workflow): array
    {
        $on = $workflow['on'] ?? $workflow[true] ?? [];
        $events = is_array($on) && !array_is_list($on) ? array_keys($on) : (array) $on;

        return array_values(array_map('strval', $events));
    }
}
