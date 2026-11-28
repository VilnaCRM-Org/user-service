<?php

declare(strict_types=1);

namespace App\Shared\Application\OpenApi\Factory\Response;

use ApiPlatform\OpenApi\Model\Response;
use App\Shared\Application\OpenApi\Builder\ResponseBuilder;
use App\Shared\Application\OpenApi\Enum\Requirement;
use App\Shared\Application\OpenApi\ValueObject\Parameter;
use App\Shared\Infrastructure\Fixture\SchemathesisFixtures;

final class UserCreatedResponseFactory implements AbstractResponseFactory
{
    public function __construct(private ResponseBuilder $responseBuilder)
    {
    }

    #[\Override]
    public function getResponse(): Response
    {
        return $this->responseBuilder->build(
            'User created',
            [
                $this->getConfirmedParam(),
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

    public function getEmailParam(): Parameter
    {
        return new Parameter(
            'email',
            'string',
            SchemathesisFixtures::CREATE_USER_EMAIL
        );
    }

    public function getInitialsParam(): Parameter
    {
        return new Parameter(
            'initials',
            'string',
            SchemathesisFixtures::CREATE_USER_INITIALS
        );
    }

    public function getIdParam(): Parameter
    {
        return new Parameter(
            'id',
            'string',
            SchemathesisFixtures::CREATE_USER_ID
        );
    }

    public function getAvatarUrlParam(): Parameter
    {
        return new Parameter(
            'avatarUrl',
            ['string', 'null'],
            'https://localhost/api/avatars/0123456789abcdef0123456789abcdef.webp',
            requirement: Requirement::OPTIONAL
        );
    }
}
