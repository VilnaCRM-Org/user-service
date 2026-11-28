<?php

declare(strict_types=1);

namespace App\User\Infrastructure\Adapter;

use App\User\Application\Factory\AvatarKeyFactory;
use App\User\Domain\Contract\AvatarStorageInterface;
use App\User\Domain\Exception\AvatarStorageException;
use Symfony\Component\Filesystem\Exception\IOException;
use Symfony\Component\Filesystem\Filesystem;

/**
 * Stores avatars as flat files below one directory. In Kubernetes the directory is a
 * PersistentVolumeClaim mount shared by every replica (ReadWriteMany) or a hostPath for a
 * single replica. Keys are validated against a strict pattern, so no path can escape the root.
 */
final readonly class LocalFilesystemAvatarStorage implements AvatarStorageInterface
{
    public function __construct(
        private string $directory,
        private Filesystem $filesystem = new Filesystem()
    ) {
    }

    #[\Override]
    public function put(string $key, string $contents, string $contentType): void
    {
        $path = $this->pathFor($key)
            ?? throw new AvatarStorageException('Invalid avatar key.');

        try {
            $this->filesystem->dumpFile($path, $contents);
        } catch (IOException $error) {
            throw new AvatarStorageException('The avatar could not be stored.', 0, $error);
        }
    }

    #[\Override]
    public function get(string $key): ?string
    {
        $path = $this->pathFor($key);
        if ($path === null || !is_file($path)) {
            return null;
        }

        $contents = file_get_contents($path);

        return $contents === false ? null : $contents;
    }

    #[\Override]
    public function delete(string $key): void
    {
        $path = $this->pathFor($key);
        if ($path === null) {
            return;
        }

        try {
            $this->filesystem->remove($path);
        } catch (IOException $error) {
            throw new AvatarStorageException('The avatar could not be removed.', 0, $error);
        }
    }

    private function pathFor(string $key): ?string
    {
        if (preg_match('/^' . AvatarKeyFactory::PATTERN . '$/D', $key) !== 1) {
            return null;
        }

        return rtrim($this->directory, '/') . '/' . $key;
    }
}
