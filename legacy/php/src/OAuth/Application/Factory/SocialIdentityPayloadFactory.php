<?php

declare(strict_types=1);

namespace App\OAuth\Application\Factory;

use App\OAuth\Application\DTO\SocialIdentityPayload;
use App\OAuth\Domain\Entity\SocialIdentity;
use DateTimeInterface;

final readonly class SocialIdentityPayloadFactory
{
    public function create(SocialIdentity $identity): SocialIdentityPayload
    {
        return new SocialIdentityPayload(
            (string) $identity->getProvider(),
            $identity->getCreatedAt()->format(DateTimeInterface::ATOM),
            $identity->getLastUsedAt()->format(DateTimeInterface::ATOM),
        );
    }
}
