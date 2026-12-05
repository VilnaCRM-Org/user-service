<?php

declare(strict_types=1);

namespace App\User\Application\MessageHandler;

use App\Shared\Domain\Bus\Event\EventBusInterface;
use App\Shared\Domain\Repository\ProcessedMessageRepositoryInterface;
use App\User\Application\Message\UserRegisteredMessage;
use App\User\Domain\Factory\Event\UserRegisteredEventFactoryInterface;
use App\User\Domain\Repository\UserRepositoryInterface;
use Symfony\Component\Messenger\Handler\Acknowledger;
use Symfony\Component\Messenger\Handler\BatchHandlerInterface;
use Symfony\Component\Messenger\Handler\BatchHandlerTrait;
use Symfony\Component\Uid\Factory\UuidFactory;

final class UserRegisteredBatchMessageHandler implements BatchHandlerInterface
{
    use BatchHandlerTrait;

    public function __construct(
        private UserRepositoryInterface $userRepository,
        private EventBusInterface $eventBus,
        private UserRegisteredEventFactoryInterface $registeredEventFactory,
        private UuidFactory $uuidFactory,
        private ProcessedMessageRepositoryInterface $processedMessages,
    ) {
    }

    public function __invoke(
        UserRegisteredMessage $message,
        Acknowledger $ack
    ): mixed {
        return $this->handle($message, $ack);
    }

    /**
     * @param list<array{0: UserRegisteredMessage, 1: Acknowledger}> $jobs
     */
    #[\Override]
    private function process(array $jobs): void
    {
        foreach ($jobs as [$message, $ack]) {
            $this->handleJob($message, $ack);
        }
    }

    private function handleJob(
        UserRegisteredMessage $message,
        Acknowledger $ack
    ): void {
        try {
            $user = $message->user;

            if (!$this->wasProcessed($message)) {
                $this->register($message);
            }

            $ack->ack($user);
        } catch (\Throwable $e) {
            $ack->nack($e);
        }
    }

    private function wasProcessed(UserRegisteredMessage $message): bool
    {
        return $this->processedMessages->hasProcessed(
            UserRegisteredMessage::class,
            $message->idempotencyKey()
        );
    }

    private function register(UserRegisteredMessage $message): void
    {
        $user = $message->user;
        $this->userRepository->save($user);
        $this->eventBus->publish(
            $this->registeredEventFactory->create(
                $user,
                (string) $this->uuidFactory->create()
            )
        );
        $this->processedMessages->markProcessed(
            UserRegisteredMessage::class,
            $message->idempotencyKey()
        );
    }
}
