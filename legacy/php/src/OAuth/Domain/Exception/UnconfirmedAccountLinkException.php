<?php

declare(strict_types=1);

namespace App\OAuth\Domain\Exception;

use RuntimeException;

final class UnconfirmedAccountLinkException extends RuntimeException
{
    public function __construct()
    {
        parent::__construct(
            'Refusing to link a social identity to an unconfirmed local account'
        );
    }
}
