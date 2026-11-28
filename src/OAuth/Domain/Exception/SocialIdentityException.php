<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

use App\User\Domain\Exception\DomainException;

/**
 * Base of the refusals raised while linking, unlinking or signing in with a
 * social identity. The error code is the stable contract of the refusal.
 */
abstract class SocialIdentityException extends DomainException
{
    abstract public function getErrorCode(): string;
}
