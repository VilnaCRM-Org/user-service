<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Tells whether a workflow or job `permissions` value can write repository contents or
 * packages (#478, #450).
 */
final class WorkflowPermissionInspector
{
    public function grantsContentsWrite(array|string|int|float|bool|null $permissions): bool
    {
        return $this->grantsWrite($permissions, 'contents');
    }

    public function grantsPackagesWrite(array|string|int|float|bool|null $permissions): bool
    {
        return $this->grantsWrite($permissions, 'packages');
    }

    private function grantsWrite(array|string|int|float|bool|null $permissions, string $scope): bool
    {
        if (is_string($permissions)) {
            return $permissions === 'write-all';
        }
        if (!is_array($permissions)) {
            return false;
        }

        return ($permissions[$scope] ?? '') === 'write';
    }
}
