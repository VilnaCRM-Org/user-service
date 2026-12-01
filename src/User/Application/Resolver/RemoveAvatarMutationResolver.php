<?php

declare(strict_types=1);

namespace App\User\Application\Resolver;

use ApiPlatform\GraphQl\Resolver\MutationResolverInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\RemoveUserAvatarCommandFactoryInterface;
use App\User\Domain\Entity\User;

final readonly class RemoveAvatarMutationResolver implements MutationResolverInterface
{
    public function __construct(
        private CommandBusInterface $commandBus,
        private RemoveUserAvatarCommandFactoryInterface $commandFactory,
    ) {
    }

    /**
     * @param User $item
     * @param array<string,string> $context
     *
     * @return User
     */
    #[\Override]
    public function __invoke(?object $item, array $context): ?object
    {
        $this->commandBus->dispatch($this->commandFactory->create($item));

        return $item;
    }
}
