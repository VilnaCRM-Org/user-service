<?php

declare(strict_types=1);

namespace App\User\Domain\Exception;

use function sprintf;

use Throwable;

final class DuplicateEmailException extends DomainException
{
    public const ERROR_CODE = 'EMAIL_ALREADY_REGISTERED';

    public function __construct(
        string $email,
        ?Throwable $previous = null,
    ) {
        parent::__construct(
            sprintf('Email "%s" is already registered', $email),
            0,
            $previous
        );
    }

    /**
     * @psalm-return 'EMAIL_ALREADY_REGISTERED'
     */
    #[\Override]
    public function getErrorCode(): string
    {
        return self::ERROR_CODE;
    }

    /**
     * @psalm-return 'email.not.unique'
     */
    #[\Override]
    public function getTranslationTemplate(): string
    {
        return 'email.not.unique';
    }
}
