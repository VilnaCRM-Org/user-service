<?php

declare(strict_types=1);

namespace App\Tests\Behat\AvatarContext;

/**
 * Counts the objects of the test avatar store, to prove that rejected uploads store nothing.
 */
final readonly class AvatarStorageDirectory
{
    public function __construct(private string $directory)
    {
    }

    public function count(): int
    {
        $files = glob(rtrim($this->directory, '/') . '/*.webp');

        return $files === false ? 0 : count($files);
    }
}
