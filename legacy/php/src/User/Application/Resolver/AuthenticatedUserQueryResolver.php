<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use App\User\Application\DTO\AuthorizationUserDto;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Domain\Exception\UserNotFoundException;
use Symfony\Bundle\SecurityBundle\Security;

/**
 * Resolves the GraphQL `meUser` query: the user the access token belongs to.
 *
 * The identity comes from the authenticated token (Bearer header or the
 * auth cookie), never from a client-supplied argument. Returns null when the
 * token's user no longer exists.
 *
 * It does not implement `QueryItemResolverInterface`, whose return type is a
 * non-nullable `object`; it is tagged `api_platform.graphql.resolver` in
 * `config/services.yaml` instead, which the API Platform resolver locator
 * accepts and which lets the query answer `null`.
 */
final readonly class AuthenticatedUserQueryResolver
{
    public function __construct(
        private Security $security,
        private GetUserQueryHandlerInterface $getUserQueryHandler,
    ) {
    }

    /**
     * API Platform calls the resolver positionally with the item and the
     * context; PHP ignores the surplus arguments, and identity comes from
     * the security token only.
     */
    public function __invoke(): ?object
    {
        $user = $this->security->getUser();
        if (!$user instanceof AuthorizationUserDto) {
            return null;
        }

        try {
            return $this->getUserQueryHandler->handle((string) $user->getId());
        } catch (UserNotFoundException) {
            return null;
        }
    }
}
