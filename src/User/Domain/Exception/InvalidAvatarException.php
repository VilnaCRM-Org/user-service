<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

final class InvalidAvatarException extends DomainException
{
    /**
     * @psalm-return 'error.invalid-avatar'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'error.invalid-avatar';
    }

    /**
     * @return array<string>
     *
     * @psalm-return array{reason: string}
     */
    #[\Override]
    public function getTranslationArgs(): array
    {
        return ['reason' => $this->getMessage()];
    }
}
