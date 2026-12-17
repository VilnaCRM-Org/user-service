<?php

declare(strict_types=1);

namespace App\OAuth\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\OAuth\Application\Command\UnlinkSocialIdentityCommand;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\AuthPayloadFactory;
use App\User\Application\Resolver\CurrentUserIdentityResolver;

final readonly class UnlinkSocialIdentityMutationResolver implements
    MutationResolverInterface
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private AuthPayloadFactory $authPayloadFactory,
        private CurrentUserIdentityResolver $currentUserIdentityResolver,
    ) {
    }

    /**
     * @param array<string, mixed> $context
     */
    #[\Override]
    public function __invoke(?object $item, array $context): object
    {
        $args = $context['args']['input'] ?? [];
        $provider = $args['provider'] ?? '';
        $twoFactorCode = $args['twoFactorCode'] ?? null;

        $this->commandBus->dispatch(new UnlinkSocialIdentityCommand(
            is_string($provider) ? $provider : '',
            $this->currentUserIdentityResolver->resolveUserId(),
            $this->currentUserIdentityResolver->resolveSessionIdOrFail(),
            is_string($twoFactorCode) ? $twoFactorCode : null,
        ));

        return $this->authPayloadFactory->createSuccessPayload();
    }
}
