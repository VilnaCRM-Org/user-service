<?php

declare(strict_types=1);

namespace App\User\Application\Processor;

use ApiPlatform\Metadata\Operation;
use ApiPlatform\State\ProcessorInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\RemoveUserAvatarCommandFactoryInterface;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\OwnershipValidatorInterface;

/**
 * @implements ProcessorInterface<null, null>
 */
final readonly class UserAvatarRemoveProcessor implements ProcessorInterface
{
    public function __construct(
        private GetUserQueryHandlerInterface $getUserQueryHandler,
        private OwnershipValidatorInterface $ownershipValidator,
        private RemoveUserAvatarCommandFactoryInterface $commandFactory,
        private CommandBusInterface $commandBus,
    ) {
    }

    /**
     * @param array<string,string> $context
     * @param array<string,string> $uriVariables
     */
    #[\Override]
    public function process(
        mixed $data,
        Operation $operation,
        array $uriVariables = [],
        array $context = []
    ): null {
        $user = $this->getUserQueryHandler->handle($uriVariables['id']);
        $this->ownershipValidator->assertOwnership($user->getId());

        $this->commandBus->dispatch($this->commandFactory->create($user));

        return null;
    }
}
