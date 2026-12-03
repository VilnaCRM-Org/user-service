<?php

declare(strict_types=1);

namespace App\Tools;

/**
 * Tells whether a workflow or job `permissions` value can write repository contents (#478).
 */
final class WorkflowPermissionInspector
{
    public function grantsContentsWrite(array|string|int|float|bool|null $permissions): bool
    {
        if (is_string($permissions)) {
            return $permissions === 'write-all';
        }
        if (!is_array($permissions)) {
            return false;
        }

        return ($permissions['contents'] ?? '') === 'write';
    }
}
