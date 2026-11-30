<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Response;

use ApiPlatform\OpenApi\Model\Response;
use App\Shared\Application\OpenApi\Builder\ArrayResponseBuilder;
use App\Shared\Application\OpenApi\Enum\Requirement;
use App\Shared\Application\OpenApi\ValueObject\Parameter;

final class UsersReturnedFactory implements AbstractResponseFactory
{
    public function __construct(private ArrayResponseBuilder $responseBuilder)
    {
    }

    #[\Override]
    public function getResponse(): Response
    {
        return $this->responseBuilder->build(
            'Users returned',
            [
                $this->getConfirmedParam(),
                $this->getTwoFactorEnabledParam(),
                $this->getEmailParam(),
                $this->getInitialsParam(),
                $this->getIdParam(),
                $this->getAvatarUrlParam(),
            ],
            []
        );
    }

    public function getConfirmedParam(): Parameter
    {
        return new Parameter(
            'confirmed',
            'boolean',
            false
        );
    }

    public function getTwoFactorEnabledParam(): Parameter
    {
        return new Parameter(
            'twoFactorEnabled',
            'boolean',
            false,
            requirement: Requirement::OPTIONAL
        );
    }

    public function getEmailParam(): Parameter
    {
        return new Parameter(
            'email',
            'string',
            'user@example.com'
        );
    }

    public function getInitialsParam(): Parameter
    {
        return new Parameter(
            'initials',
            'string',
            'Name Surname'
        );
    }

    public function getIdParam(): Parameter
    {
        return new Parameter(
            'id',
            'string',
            '018dd6ba-e901-7a8c-b27d-65d122caca6b'
        );
    }

    public function getAvatarUrlParam(): Parameter
    {
        return new Parameter(
            'avatarUrl',
            ['string', 'null'],
            'https://localhost/api/avatars/0123456789abcdef0123456789abcdef.webp'
        );
    }
}
