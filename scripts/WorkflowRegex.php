<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Regular expression helpers that fail closed (#478): a PCRE failure such as the backtrack
 * limit raises an exception instead of returning null or false, which the checks would read as
 * "no match" or as an empty text and let a run block pass unexamined.
 */
final class WorkflowRegex
{
    public function matches(string $pattern, string $subject): bool
    {
        $result = preg_match($pattern, $subject);
        if ($result === false) {
            throw $this->failure();
        }

        return $result === 1;
    }

    /**
     * @return list<list<string>> the groups of the pattern, each with all its matches
     */
    public function groups(string $pattern, string $subject): array
    {
        $groups = [];
        if (preg_match_all($pattern, $subject, $groups) === false) {
            throw $this->failure();
        }

        return array_values($groups);
    }

    public function replace(string $pattern, string $replacement, string $subject): string
    {
        $result = preg_replace($pattern, $replacement, $subject);
        if ($result === null) {
            throw $this->failure();
        }

        return $result;
    }

    /**
     * @param callable(array<int|string, string>): string $callback
     */
    public function replaceCallback(string $pattern, callable $callback, string $subject): string
    {
        $result = preg_replace_callback($pattern, $callback, $subject);
        if ($result === null) {
            throw $this->failure();
        }

        return $result;
    }

    private function failure(): \RuntimeException
    {
        return new \RuntimeException(
            sprintf('regular expression failed: %s', preg_last_error_msg()),
        );
    }
}
