<?php

declare(strict_types=1);

namespace App\User\Domain\Contract;

interface AvatarImageNormalizerInterface
{
    /**
     * Validates the uploaded bytes by content (type, size, dimensions) and
     * returns a re-encoded, fixed-size image without any metadata.
     *
     * @throws \App\User\Domain\Exception\InvalidAvatarException when not an acceptable image
     */
    public function normalize(string $contents): string;
}
