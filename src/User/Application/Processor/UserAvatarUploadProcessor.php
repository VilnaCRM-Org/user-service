<?php

declare(strict_types=1);

namespace App\User\Application\Processor;

use ApiPlatform\Metadata\Operation;
use ApiPlatform\State\ProcessorInterface;
use App\Shared\Domain\Bus\Command\CommandBusInterface;
use App\User\Application\Factory\UploadUserAvatarCommandFactoryInterface;
use App\User\Application\Provider\AvatarUploadContentProvider;
use App\User\Application\Query\GetUserQueryHandlerInterface;
use App\User\Application\Validator\OwnershipValidatorInterface;
use App\User\Domain\Entity\UserInterface;

/**
 * @implements ProcessorInterface<null, UserInterface>
 */
final readonly class UserAvatarUploadProcessor implements ProcessorInterface
{
    public function __construct(
        private GetUserQueryHandlerInterface $getUserQueryHandler,
        private OwnershipValidatorInterface $ownershipValidator,
        private AvatarUploadContentProvider $contentProvider,
        private UploadUserAvatarCommandFactoryInterface $commandFactory,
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
    ): UserInterface {
        $user = $this->getUserQueryHandler->handle($uriVariables['id']);
        $this->ownershipValidator->assertOwnership($user->getId());

        $this->commandBus->dispatch(
            $this->commandFactory->create($user, $this->contentProvider->getContent())
        );

        return $user;
    }
}
