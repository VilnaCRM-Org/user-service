<?php

declare(strict_types=1);

namespace App\OAuth\Application\Command;

use App\Shared\Domain\Bus\Command\CommandInterface;

/**
 * @psalm-api
 */
final readonly class UnlinkSocialIdentityCommand implements CommandInterface
{
    public function __construct(
        public string $provider,
        public string $userId,
        public string $sessionId,
        public ?string $twoFactorCode = null,
    ) {
    }
}
