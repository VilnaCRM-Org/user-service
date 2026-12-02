<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Response;

use ApiPlatform\OpenApi\Model\Response;
use App\Shared\Application\OpenApi\Builder\ResponseBuilder;
use App\Shared\Application\OpenApi\ValueObject\Parameter;
use App\Shared\Infrastructure\Fixture\SchemathesisFixtures;

final class UserUpdatedResponseFactory implements AbstractResponseFactory
{
    public function __construct(private ResponseBuilder $responseBuilder)
    {
    }

    /**
     * @psalm-api
     */
    #[\Override]
    public function getResponse(): Response
    {
        return $this->responseBuilder->build(
            'User updated',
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

    private function getConfirmedParam(): Parameter
    {
        return new Parameter(
            'confirmed',
            'boolean',
            false
        );
    }

    private function getTwoFactorEnabledParam(): Parameter
    {
        return new Parameter(
            'twoFactorEnabled',
            'boolean',
            false
        );
    }

    private function getEmailParam(): Parameter
    {
        return new Parameter(
            'email',
            'string',
            SchemathesisFixtures::UPDATE_USER_EMAIL
        );
    }

    private function getInitialsParam(): Parameter
    {
        return new Parameter(
            'initials',
            'string',
            SchemathesisFixtures::UPDATE_USER_INITIALS
        );
    }

    private function getIdParam(): Parameter
    {
        return new Parameter(
            'id',
            'string',
            SchemathesisFixtures::UPDATE_USER_ID
        );
    }

    private function getAvatarUrlParam(): Parameter
    {
        return new Parameter(
            'avatarUrl',
            ['string', 'null'],
            'https://localhost/api/avatars/0123456789abcdef0123456789abcdef.webp'
        );
    }
}
