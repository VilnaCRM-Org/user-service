<?php

declare(strict_types=1);

namespace App\User\Application\Provider;

use App\User\Domain\Exception\InvalidAvatarException;
use Symfony\Component\HttpFoundation\File\UploadedFile;
use Symfony\Component\HttpFoundation\RequestStack;

/**
 * Reads the multipart `avatar` part of the current request. At most
 * `$maxBytes + 1` bytes are read so an oversized upload is rejected by the
 * image normalizer without being loaded into memory.
 */
final readonly class AvatarUploadContentProvider
{
    public const FIELD_NAME = 'avatar';

    public function __construct(
        private RequestStack $requestStack,
        private int $maxBytes
    ) {
    }

    public function getContent(): string
    {
        $file = $this->requestStack->getCurrentRequest()?->files->get(self::FIELD_NAME);

        if (!$file instanceof UploadedFile) {
            throw new InvalidAvatarException(
                'A multipart file part named "avatar" is required.'
            );
        }

        if (!$file->isValid()) {
            throw new InvalidAvatarException('The file could not be uploaded.');
        }

        $contents = file_get_contents($file->getPathname(), false, null, 0, $this->maxBytes + 1);

        return $contents === false ? '' : $contents;
    }
}
